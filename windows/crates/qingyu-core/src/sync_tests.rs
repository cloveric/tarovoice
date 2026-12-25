use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::cloud_client::{CloudClient, CloudFailure, CloudNews};
use crate::fake_cloud::{FakeCloud, Record};
use crate::key_handover::{ask_for_key, Asking, KeyGiver};
use crate::models::{AppSettings, AssociationRule, AssociationSource, LexiconEntry};
use crate::store::LexiconStore;
use crate::sync_engine::{ClipShelf, CloudSession, SharedClip, SyncEngine, SyncHalt, SyncOutcome};
use crate::sync_keys::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vectors {
    account_key: String,
    key_id: String,
    record_id: String,
    recovered: String,
    wrapped: String,
    blob: String,
    received: String,
    sealed: String,
    account_id: String,
    device_id: String,
    private_key: String,
    number: String,
    answer: String,
    public_key: String,
    commitment: String,
    digits: String,
    decrypted: Value,
}

#[derive(Deserialize, PartialEq, Debug)]
struct Value {
    term: String,
    aliases: Vec<String>,
}

/// The server, the phones and the Mac use the same file.
#[test]
fn every_device_encrypts_the_same_way() {
    let v: Vectors = serde_json::from_str(include_str!("../../../../eval/sync_vectors.json")).unwrap();
    let bytes = |text: &str| from_base64_url(text).unwrap();
    let key = AccountKey::from_bytes(&bytes(&v.account_key)).unwrap();
    assert_eq!(key.id(), v.key_id);
    assert_eq!(key.record_id(SyncCollection::Lexicon, &["清语"]), v.record_id);
    let text = key.decrypt(&bytes(&v.blob), SyncCollection::Lexicon, &v.record_id).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&text).unwrap(), v.decrypted);
    assert!(key.decrypt(&bytes(&v.blob), SyncCollection::Clipboard, &v.record_id).is_err());
    assert_eq!(AccountKey::unwrapped(&bytes(&v.wrapped), "abcd efgh jkmn pqrs tvwx yzoi 2345").unwrap().id(), v.recovered);
    let secret = |text: &str| bytes(text).try_into().unwrap();
    let mut request = KeyRequest::with_secrets(&v.account_id, &v.device_id, secret(&v.private_key), secret(&v.number));
    assert_eq!(to_base64_url(&request.commitment()), v.commitment);
    let (shown, digits) = request.reveal(&bytes(&v.answer)).unwrap();
    assert_eq!([to_base64_url(&shown.public_key), to_base64_url(&shown.number), digits], [v.public_key, v.number, v.digits]);
    assert_eq!(request.receive(&bytes(&v.sealed)).unwrap().id(), v.received);
    assert!(request.reveal(&bytes(&v.answer)).is_err(), "only once");
}

#[test]
fn what_one_device_wraps_another_opens() {
    let key = AccountKey::generate();
    let code = AccountKey::new_recovery_code();
    assert_eq!(code.len(), 34);
    assert_eq!(AccountKey::unwrapped(&key.wrapped(&code).unwrap(), &code.to_lowercase()).unwrap(), key);
    assert!(AccountKey::unwrapped(&key.wrapped(&code).unwrap(), &AccountKey::new_recovery_code()).is_err());
    for length in [0, 1, 63, 64, 200] {
        let text = vec![0x80; length];
        let blob = key.encrypt(&text, SyncCollection::Clipboard, "id");
        assert_eq!((blob.len() - 29) % 64, 0);
        assert_eq!(key.decrypt(&blob, SyncCollection::Clipboard, "id").unwrap(), text);
        assert!(key.decrypt(&blob, SyncCollection::Clipboard, "other").is_err());
        assert!(key.decrypt(&blob[..blob.len() - 1], SyncCollection::Clipboard, "id").is_err());
    }
    assert!(!format!("{key:?}").contains(&to_base64_url(key.bytes())));
}

#[test]
fn the_phone_hands_the_key_over_and_nobody_comes_between() {
    let key = AccountKey::generate();
    let mut computer = KeyRequest::new("a", "d");
    let phone = KeyGrant::new("a", "d", &computer.commitment());
    assert!(computer.receive(&[0; 80]).is_err(), "nothing before the answer");
    let (shown, digits) = computer.reveal(&phone.answer).unwrap();
    assert_eq!(digits.len(), 6);
    assert_eq!(phone.digits(&shown).unwrap(), digits);
    assert_eq!(computer.receive(&phone.seal(&key, &shown).unwrap()).unwrap(), key);
    // Another public key than the one it bound itself to.
    let theirs = KeyRequest::new("a", "d").reveal(&phone.answer).unwrap().0;
    assert_eq!(phone.seal(&key, &theirs), Err(SyncError::NotTheDevice));
    // Somebody in between answers the computer himself: the digits differ.
    assert_ne!(KeyRequest::new("a", "d").reveal(&[1; 32]).unwrap().1, digits);
    assert_eq!(AccountKey::unwrapped(&[], "清语"), Err(SyncError::NotACode));
    let name = |name: &str| SyncDevice::new(name, SyncPlatform::Windows).name;
    assert_eq!(name(&"长👩‍👩‍👧".repeat(20)).encode_utf16().count(), 55);
    assert_eq!(name(" \n"), "windows");
    assert_eq!(name(" 书房\n的 "), "书房的");
}

#[test]
fn the_browser_brings_the_code_back() {
    let web = WebSignIn::new(SignInProvider::Google, "http://127.0.0.1:50000/signed-in".into());
    let page = web.page(&"https://cloud.example/".parse().unwrap());
    let asked: std::collections::HashMap<_, _> = page.query_pairs().into_owned().collect();
    assert_eq!((page.path(), asked["provider"].as_str(), &asked["redirect"]), ("/v1/login", "google", &web.redirect));
    assert_eq!(asked["challenge"], to_base64_url(&Sha256::digest(&web.verifier)));
    assert!(!page.as_str().contains(&web.verifier));
    let state = &asked["state"];
    assert_eq!(web.code(&format!("{}?code=a%2Db&state={state}", web.redirect)).unwrap(), "a-b");
    for (address, failure) in [
        (format!("{}?code=abc&state=other", web.redirect), WebSignInFailure::SomebodyElse),
        (format!("{}x?code=abc&state={state}", web.redirect), WebSignInFailure::SomebodyElse),
        (format!("{}?error=cancelled&state={state}", web.redirect), WebSignInFailure::Cancelled),
        (format!("{}?error=expired&state={state}", web.redirect), WebSignInFailure::Failed),
    ] {
        assert_eq!(web.code(&address), Err(failure));
    }
}

#[test]
fn settings_from_before_or_after_are_read() {
    let read = |json| serde_json::from_str::<AppSettings>(json).unwrap();
    let old = read("{}");
    assert_eq!((old.sync_lexicon, old.sync_clipboard, old.take_remote_clipboard), (true, false, true));
    let new = read(r#"{"syncLexicon":false,"syncClipboard":true,"takeRemoteClipboard":"later"}"#);
    assert_eq!((new.sync_lexicon, new.sync_clipboard, new.take_remote_clipboard), (false, true, true));
    let saved = serde_json::to_value(&new).unwrap();
    assert_eq!((&saved["syncLexicon"], &saved["syncClipboard"], &saved["takeRemoteClipboard"]), (&false.into(), &true.into(), &true.into()));
}

// MARK: Several devices

struct Device {
    store: Arc<Mutex<LexiconStore>>,
    folder: PathBuf,
    session: CloudSession,
    engine: SyncEngine,
    clips: Vec<SharedClip>,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn entry(term: &str, aliases: &[&str]) -> LexiconEntry {
    let mut entry = LexiconEntry::new(term);
    entry.aliases = names(aliases);
    entry
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

impl Device {
    fn new(name: &str, cloud: &FakeCloud, key: &AccountKey) -> Self {
        Self::with(name, cloud, key, false)
    }

    fn with(name: &str, cloud: &FakeCloud, key: &AccountKey, seeds: bool) -> Self {
        let folder = std::env::temp_dir().join(format!("qingyu-sync-{}", Uuid::new_v4()));
        let store = Arc::new(Mutex::new(LexiconStore::open(Some(folder.clone()), seeds)));
        let session = CloudSession { client: CloudClient::new(&cloud.base).unwrap(), token: name.into(), key: key.clone(), device: name.into() };
        let engine = SyncEngine::new(session.clone(), "account", store.clone());
        Self { store, folder, session, engine, clips: Vec::new() }
    }

    fn restart(&mut self) {
        self.engine = SyncEngine::new(self.session.clone(), "account", self.store.clone());
    }

    fn store(&self) -> MutexGuard<'_, LexiconStore> {
        self.store.lock().unwrap()
    }

    async fn run(&mut self, lexicon: bool, sends: bool) -> Result<SyncOutcome, SyncHalt> {
        let outcome = self.engine.run(lexicon, sends).await?;
        self.clips.extend(outcome.clips.iter().cloned());
        Ok(outcome)
    }

    async fn sync(&mut self) -> SyncOutcome {
        self.run(true, true).await.unwrap()
    }

    fn set(&self, entries: Vec<LexiconEntry>) {
        assert!(self.store().replace_entries(entries));
    }

    fn add(&self, term: &str, aliases: &[&str]) {
        let mut entries = self.store().entries.clone();
        entries.push(entry(term, aliases));
        self.set(entries);
    }

    fn change(&self, term: &str, edit: impl Fn(&mut LexiconEntry)) {
        let mut entries = self.store().entries.clone();
        entries.iter_mut().filter(|e| e.term == term).for_each(edit);
        self.set(entries);
    }

    fn delete(&self, term: &str) {
        let mut entries = self.store().entries.clone();
        entries.retain(|e| e.term != term);
        self.set(entries);
    }

    fn terms(&self) -> Vec<String> {
        let mut terms: Vec<String> = self.store().entries.iter().map(|e| e.term.clone()).collect();
        terms.sort();
        terms
    }

    fn get(&self, term: &str) -> Option<LexiconEntry> {
        self.store().entries.iter().find(|e| e.term == term).cloned()
    }

    fn aliases(&self, term: &str) -> BTreeSet<String> {
        self.get(term).unwrap().aliases.into_iter().collect()
    }
}

fn sorted(terms: &[&str]) -> Vec<String> {
    let mut terms = names(terms);
    terms.sort();
    terms
}

fn set(terms: &[&str]) -> BTreeSet<String> {
    names(terms).into_iter().collect()
}

#[tokio::test]
async fn words_and_phrases_reach_the_other_device() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    pc.add("清语", &["轻语"]);
    let mut rule = AssociationRule::new("收到", "我马上看。", "常用续写", 12);
    rule.source = AssociationSource::Custom;
    pc.store().replace_associations(vec![rule]);
    pc.sync().await;
    assert_eq!(pc.store().synced_changes, 0);
    assert!(phone.sync().await.changed_lexicon);
    assert!(phone.store().synced_changes > 0);
    assert_eq!(phone.get("清语").unwrap().aliases, ["轻语"]);
    let rule = phone.store().associations[0].clone();
    assert_eq!((rule.suggestion.as_str(), rule.weight, rule.source), ("我马上看。", 12, AssociationSource::Custom));
    // It is on the disk, and nothing on the server says what it is.
    assert_eq!(LexiconStore::open(Some(phone.folder.clone()), false).entries[0].term, "清语");
    assert!(!cloud.state().records.values().any(|r| format!("{}{:?}", r.id, r.blob).contains("清语")));

    // Using a word is not a change.
    let known = cloud.state().seq;
    phone.store().record_usage("清语真好用");
    let used = phone.get("清语").unwrap();
    assert!(used.frequency > 1);
    assert!(!phone.sync().await.changed_lexicon);
    assert_eq!(cloud.state().seq, known);
    pc.change("清语", |e| e.pinned = true);
    pc.sync().await;
    phone.sync().await;
    let now = phone.get("清语").unwrap();
    assert_eq!((now.pinned, now.frequency, now.id), (true, used.frequency, used.id));
}

#[tokio::test]
async fn deleting_goes_everywhere_but_never_over_a_change() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    for term in ["甲", "乙", "丙"] {
        pc.add(term, &[]);
    }
    pc.sync().await;
    phone.sync().await;
    pc.delete("甲");
    pc.sync().await;
    phone.sync().await;
    assert_eq!(phone.terms(), sorted(&["乙", "丙"]));
    // Deleted here, changed there at the same time.
    pc.delete("乙");
    phone.change("乙", |e| e.aliases = names(&["一"]));
    phone.sync().await;
    pc.sync().await;
    phone.sync().await;
    assert_eq!(pc.get("乙").unwrap().aliases, ["一"]);
    assert_eq!(phone.get("乙").unwrap().aliases, ["一"]);
    phone.delete("丙");
    pc.change("丙", |e| e.note = "留着".into());
    phone.sync().await;
    pc.sync().await;
    phone.sync().await;
    assert_eq!(phone.get("丙").unwrap().note, "留着");
    // A deleted word can come back.
    phone.add("甲", &[]);
    phone.sync().await;
    pc.sync().await;
    assert_eq!(pc.terms(), phone.terms());
    assert!(pc.get("甲").is_some());
}

#[tokio::test]
async fn two_devices_teach_the_same_word() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let device = |name| Device::new(name, &cloud, &key);
    let (mut mac, mut phone, mut pc) = (device("Mac"), device("iPhone"), device("PC"));
    mac.add("TaroBird", &[]);
    mac.sync().await;
    phone.sync().await;
    mac.change("TaroBird", |e| (e.aliases, e.history_aliases) = (names(&["太罗鸟"]), names(&["太罗鸟"])));
    phone.change("TaroBird", |e| (e.aliases, e.note) = (names(&["塔罗"]), "我的软件".into()));
    mac.sync().await;
    phone.sync().await;
    mac.sync().await;
    assert_eq!(mac.aliases("TaroBird"), set(&["太罗鸟", "塔罗"]));
    assert_eq!(phone.aliases("TaroBird"), set(&["太罗鸟", "塔罗"]));
    assert_eq!(mac.get("TaroBird").unwrap().note, "我的软件");
    // Taken back on one, still there on the other, which changed something else.
    phone.change("TaroBird", |e| {
        e.aliases.retain(|a| a != "太罗鸟");
        (e.history_aliases, e.rejected_aliases) = (Vec::new(), names(&["太罗鸟"]));
    });
    mac.change("TaroBird", |e| e.pinned = true);
    phone.sync().await;
    mac.sync().await;
    phone.sync().await;
    assert_eq!(mac.aliases("TaroBird"), set(&["塔罗"]));
    assert!(phone.get("TaroBird").unwrap().pinned);
    // A computer that already has words of its own joins.
    pc.add("tarobird", &["芋鸟"]);
    pc.add("只在这里", &[]);
    pc.sync().await;
    mac.sync().await;
    assert_eq!(pc.aliases("TaroBird"), set(&["塔罗", "芋鸟"]));
    assert_eq!(mac.terms(), ["TaroBird", "只在这里"]);
    let settled = cloud.state().seq;
    for device in [&mut mac, &mut phone, &mut pc] {
        device.sync().await;
    }
    mac.sync().await;
    assert_eq!(cloud.state().seq, settled);
    assert_eq!(phone.terms(), mac.terms());
}

#[tokio::test]
async fn words_that_came_with_the_app_do_not_return() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut mac, mut pc) = (Device::with("Mac", &cloud, &key, true), Device::with("PC", &cloud, &key, true));
    let count = mac.terms().len();
    mac.sync().await;
    mac.delete("GitHub");
    mac.sync().await;
    pc.sync().await;
    assert!(pc.get("GitHub").is_none());
    assert_eq!(pc.terms().len(), count - 1);
    let phrases = |device: &Device| device.store().associations.iter().map(|r| r.suggestion.clone()).collect::<HashSet<_>>();
    assert_eq!(phrases(&pc), phrases(&mac));
    let live = cloud.state().records.values().filter(|r| r.blob.is_some()).count();
    assert_eq!(live, count - 1 + mac.store().associations.len());
}

#[tokio::test]
async fn an_empty_lexicon_does_not_empty_the_others() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    pc.set((0..30).map(|i| entry(&format!("词{i}"), &[])).collect());
    pc.sync().await;
    phone.sync().await;
    pc.set(Vec::new());
    assert_eq!(pc.run(true, true).await.unwrap_err(), SyncHalt::ManyDeleted(30));
    phone.sync().await;
    assert_eq!(phone.terms().len(), 30);
    // Bring them back …
    pc.engine.start_over();
    pc.sync().await;
    assert_eq!(pc.terms().len(), 30);
    // … or mean it.
    pc.set(Vec::new());
    pc.engine.deletions_are_meant = true;
    pc.sync().await;
    phone.sync().await;
    assert!(phone.terms().is_empty());
}

#[tokio::test]
async fn a_file_that_cannot_be_read_changes_nothing_elsewhere() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    pc.add("甲", &[]);
    pc.add("乙", &[]);
    pc.sync().await;
    let file = pc.folder.join("lexicon.json");
    let good = fs::read_to_string(&file).unwrap();
    fs::write(&file, "[{").unwrap();
    pc.store().load_all(false);
    pc.restart();
    assert_eq!(pc.run(true, true).await.unwrap_err(), SyncHalt::Unreadable);
    // One word is damaged: it comes back from the cloud.
    fs::write(&file, good.replace(r#""term": "甲""#, r#""term": 5"#)).unwrap();
    pc.store().load_all(false);
    pc.restart();
    assert_eq!(pc.terms(), ["乙"]);
    pc.sync().await;
    phone.sync().await;
    assert_eq!(pc.terms(), sorted(&["甲", "乙"]));
    assert_eq!(phone.terms(), pc.terms());
}

#[tokio::test]
async fn a_device_that_was_away_for_long() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    for i in 0..5 {
        pc.add(&format!("词{i}"), &[]);
    }
    pc.sync().await;
    phone.sync().await;
    pc.delete("词0");
    pc.delete("词1");
    pc.add("新词", &[]);
    pc.sync().await;
    {
        // The server forgot the deletions meanwhile.
        let mut state = cloud.state();
        state.records.retain(|_, r| r.blob.is_some());
        state.purged = state.seq;
    }
    for i in 2..5 {
        pc.change(&format!("词{i}"), |e| e.pinned = true);
    }
    pc.sync().await;
    {
        let mut state = cloud.state();
        state.page_size = 2;
        // And the first download breaks off after a page.
        state.requests.clear();
        state.answer = Some(|request, count| (request == "GET /v1/sync" && count == 2).then(|| (503, serde_json::json!({}))));
    }
    phone.add("手机的词", &[]);
    phone.change("词1", |e| e.note = "改过".into());
    assert_eq!(phone.run(true, true).await.unwrap_err(), SyncHalt::Cloud(CloudFailure { status: 503, code: "unknown".into() }));
    phone.sync().await;
    pc.sync().await;
    assert_eq!(phone.terms(), sorted(&["手机的词", "新词", "词1", "词2", "词3", "词4"]));
    assert_eq!(pc.terms(), phone.terms());
}

#[tokio::test]
async fn a_server_that_went_back_takes_nothing_away() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let mut pc = Device::new("PC", &cloud, &key);
    pc.add("甲", &[]);
    pc.sync().await;
    let records = cloud.state().records.clone();
    let seq = cloud.state().seq;
    pc.add("乙", &[]);
    pc.add("丙", &[]);
    pc.sync().await;
    {
        let mut state = cloud.state();
        (state.records, state.seq) = (records, seq);
    }
    pc.sync().await;
    assert_eq!(pc.terms(), sorted(&["甲", "乙", "丙"]));
    assert_eq!(cloud.state().records.len(), 3);
}

#[tokio::test]
async fn after_the_membership_ended() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    pc.add("甲", &[]);
    pc.sync().await;
    cloud.state().active = false;
    pc.add("乙", &[]);
    let refused = CloudFailure { status: 402, code: "membership_required".into() };
    assert_eq!(pc.run(true, true).await.unwrap_err(), SyncHalt::Cloud(refused));
    phone.run(true, false).await.unwrap();
    assert_eq!(phone.terms(), ["甲"]);
    assert_eq!(pc.terms(), sorted(&["甲", "乙"]));
    cloud.state().active = true;
    pc.sync().await;
    phone.sync().await;
    assert_eq!(phone.terms(), pc.terms());
}

#[tokio::test]
async fn many_words_and_one_that_is_too_long() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    cloud.state().page_size = 50;
    let mut long = entry("长", &[]);
    long.note = "很长".repeat(3000);
    pc.set((0..700).map(|i| entry(&format!("词{i}"), &[&format!("别名{i}")])).chain([long]).collect());
    pc.sync().await;
    assert_eq!(cloud.count("POST /v1/sync"), 4);
    phone.sync().await;
    assert_eq!(phone.terms().len(), 700);
    assert!(phone.get("长").is_none());
    // The sender does not fetch its own words again.
    cloud.state().requests.clear();
    pc.sync().await;
    assert_eq!(cloud.state().requests, ["GET /v1/sync"]);
}

#[tokio::test]
async fn the_lexicon_can_be_turned_on_later() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    pc.add("甲", &[]);
    pc.sync().await;
    phone.run(false, true).await.unwrap();
    assert!(phone.terms().is_empty());
    phone.engine.read_again();
    phone.sync().await;
    assert_eq!(phone.terms(), ["甲"]);
    // And off for a while.
    phone.run(false, true).await.unwrap();
    pc.delete("甲");
    pc.add("乙", &[]);
    pc.sync().await;
    phone.run(false, true).await.unwrap();
    phone.restart();
    phone.engine.read_again();
    phone.sync().await;
    assert_eq!(phone.terms(), ["乙"]);
}

#[tokio::test]
async fn copied_text() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    let texts = |clips: &[SharedClip]| clips.iter().map(|c| c.text.clone()).collect::<Vec<_>>();
    let first = pc.session.share("地址：长安街 1 号").await.unwrap();
    let second = pc.session.share("👋🏽\nline").await.unwrap();
    phone.sync().await;
    assert_eq!(texts(&phone.clips), [first.text.clone(), second.text.clone()]);
    assert_eq!(phone.clips[0].from, "PC");
    // Copied again: one entry, at the front.
    assert_eq!(phone.session.share(&first.text).await.unwrap().id, first.id);
    let all = pc.session.clips().await.unwrap();
    assert_eq!(texts(&all), [first.text.clone(), second.text.clone()]);
    assert_eq!(all[0].from, "iPhone");
    pc.session.remove(&first.id).await.unwrap();
    assert_eq!(texts(&phone.session.clips().await.unwrap()), [second.text]);
    assert_eq!(phone.sync().await.removed_clips, HashSet::from([first.id]));
    assert!(!pc.folder.join("sync.json").exists());
}

/// Something a newer version wrote is neither read nor overwritten.
#[tokio::test]
async fn unknown_things_are_left_alone() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let mut pc = Device::new("PC", &cloud, &key);
    let id = key.record_id(SyncCollection::Lexicon, &["later", "x"]);
    let blob = key.encrypt(br#"{"kind":"later","enabled":true,"category":""}"#, SyncCollection::Lexicon, &id);
    let later = Record { collection: "lexicon".into(), id: id.clone(), seq: 1, blob: Some(to_base64_url(&blob)) };
    let name = format!("lexicon {id}");
    {
        let mut state = cloud.state();
        state.seq = 1;
        state.records.insert(name.clone(), later);
    }
    pc.add("甲", &[]);
    pc.sync().await;
    pc.sync().await;
    assert_eq!(pc.terms(), ["甲"]);
    assert_eq!(cloud.state().records[&name].seq, 1);
}

/// A page of a full download may end before the last deletion that the server forgot. That is no reason to start again.
#[tokio::test]
async fn a_long_download_with_forgotten_deletions_gets_to_its_end() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (mut pc, mut phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    for term in ["甲", "乙", "丙"] {
        pc.add(term, &[]);
    }
    pc.sync().await;
    {
        let mut state = cloud.state();
        (state.purged, state.page_size) = (state.seq, 1);
        state.requests.clear();
    }
    phone.sync().await;
    assert_eq!(phone.terms(), sorted(&["甲", "乙", "丙"]));
    assert_eq!(cloud.count("GET /v1/sync"), 3);
}

/// The name decides which record a word has. It has to be the one that the Mac and the iPhone get.
#[tokio::test]
async fn a_word_has_the_same_number_as_on_the_mac() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let mut pc = Device::new("PC", &cloud, &key);
    pc.add("ΟΔΟΣ", &[]);
    pc.sync().await;
    let id = key.record_id(SyncCollection::Lexicon, &["term", "οδοσ"]);
    assert!(cloud.state().records.contains_key(&format!("lexicon {id}")));
}

/// Both roles, over the wire.
#[tokio::test]
async fn the_phone_makes_the_key_and_lets_a_computer_in() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (client, code) = (CloudClient::new(&cloud.base).unwrap(), AccountKey::new_recovery_code());
    let mut asking = KeyRequest::new("account", "other");
    assert_eq!(client.request_key(&asking.commitment(), "pc").await.unwrap_err().code, "no_key");
    client.set_key(key.id(), &key.wrapped(&code).unwrap(), "phone").await.unwrap();
    assert_eq!(AccountKey::unwrapped(&client.recovery("pc").await.unwrap(), &code).unwrap().bytes(), key.bytes());
    let other = AccountKey::generate();
    assert_eq!(client.set_key(other.id(), &other.wrapped(&code).unwrap(), "phone").await.unwrap_err().code, "key_exists");

    client.request_key(&asking.commitment(), "pc").await.unwrap();
    let new = client.waiting("phone").await.unwrap().remove(0);
    assert_eq!((new.name.as_str(), new.answered.as_str(), new.shown()), ("PC", "no", None));
    let grant = KeyGrant::new("account", &new.device_id, &from_base64_url(&new.commitment).unwrap());
    client.answer(&grant, &new.device_id, "phone").await.unwrap();
    let answer = client.key_answer("pc").await.unwrap().unwrap().answer.unwrap();
    let (shown, digits) = asking.reveal(&from_base64_url(&answer).unwrap()).unwrap();
    client.reveal(&shown, "pc").await.unwrap();
    let waiting = client.waiting("phone").await.unwrap().remove(0);
    let shown = waiting.shown().unwrap();
    assert_eq!((waiting.answered.as_str(), grant.digits(&shown).unwrap()), ("here", digits));
    client.approve(&grant.seal(&key, &shown).unwrap(), &new.device_id, "phone").await.unwrap();
    let sealed = client.key_answer("pc").await.unwrap().unwrap().sealed.unwrap();
    assert_eq!(asking.receive(&from_base64_url(&sealed).unwrap()).unwrap().bytes(), key.bytes());
    assert_eq!(client.waiting("phone").await.unwrap(), []);
    // Nobody has the key or the code any more.
    client.start_over(other.id(), &other.wrapped("0000-0000-0000-0000-0000-0000-0001").unwrap(), "phone").await.unwrap();
    assert!(AccountKey::unwrapped(&client.recovery("pc").await.unwrap(), &code).is_err());
}

/// The same as every device does it.
#[tokio::test]
async fn the_owner_compares_the_digits() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (client, pause) = (CloudClient::new(&cloud.base).unwrap(), Duration::from_millis(20));
    let steps = Arc::new(Mutex::new(Vec::new()));
    let ask = |device: &'static str| {
        let (client, steps) = (client.clone(), steps.clone());
        tokio::spawn(async move {
            let nap = |pause| async move { tokio::time::sleep(pause).await == () };
            ask_for_key(&client, ("account", device, "pc"), pause, nap, |step| steps.lock().unwrap().push(step)).await
        })
    };
    let asking = ask("other");
    tokio::time::sleep(pause * 5).await;
    assert_eq!(steps.lock().unwrap()[0], Asking::NobodyHasOne);
    client.set_key(key.id(), b"locked", "phone").await.unwrap();
    let giver = KeyGiver::new(CloudSession { client: client.clone(), token: "phone".into(), key: key.clone(), device: "iPhone".into() }, "account");
    let see = || async {
        loop {
            let (mut visitors, done) = giver.look().await.unwrap();
            if let Some(visitor) = visitors.pop() {
                assert!(!done);
                return visitor;
            }
            tokio::time::sleep(pause).await;
        }
    };
    let visitor = see().await;
    assert_eq!((visitor.name.as_str(), visitor.platform.as_str()), ("PC", "windows"));
    assert_eq!(steps.lock().unwrap().iter().skip_while(|step| **step == Asking::NobodyHasOne).cloned().collect::<Vec<_>>(), [Asking::Waiting, Asking::Digits { digits: visitor.digits.clone(), on: Some("iPhone".into()) }]);
    // Another device did not answer, so it has nothing to compare.
    let other = KeyGiver::new(CloudSession { client: client.clone(), token: "tablet".into(), key: key.clone(), device: "iPad".into() }, "account");
    assert_eq!(other.look().await.unwrap(), (vec![], true));
    assert_eq!(other.allow("other").await.unwrap_err(), SyncError::NotTheDevice.into());
    giver.allow("other").await.unwrap();
    assert_eq!(asking.await.unwrap().unwrap().unwrap().bytes(), key.bytes());
    assert_eq!(giver.look().await.unwrap(), (vec![], true));

    // A device that shows another key than it promised is not even offered.
    let asking = ask("somebody else");
    let refused = async {
        for _ in 0..20 {
            assert_eq!(giver.look().await.unwrap().0, vec![]);
            tokio::time::sleep(pause).await;
        }
    };
    refused.await;
    asking.abort();
}

#[tokio::test]
async fn the_shelf_fetches_only_what_is_new() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let (pc, phone) = (Device::new("PC", &cloud, &key), Device::new("iPhone", &cloud, &key));
    let texts = |shelf: &ClipShelf| shelf.clips.iter().map(|c| c.text.clone()).collect::<Vec<_>>();
    cloud.state().page_size = 2;
    for text in ["one", "two", "three"] {
        pc.session.share(text).await.unwrap();
    }
    let mut shelf = ClipShelf::default();
    shelf.refresh(&phone.session).await.unwrap();
    assert_eq!(texts(&shelf), ["three", "two", "one"]);
    // The same text again moves to the front, and what was removed is gone.
    pc.session.share("one").await.unwrap();
    pc.session.remove(&shelf.clips[1].id).await.unwrap();
    shelf.refresh(&phone.session).await.unwrap();
    assert_eq!(texts(&shelf), ["one", "three"]);
    shelf.put(phone.session.share("four").await.unwrap());
    shelf.refresh(&phone.session).await.unwrap();
    assert_eq!(texts(&shelf), ["four", "one", "three"]);
}

#[tokio::test]
async fn a_purchase_opens_the_membership() {
    let cloud = FakeCloud::start().await;
    cloud.state().active = false;
    let client = CloudClient::new(&cloud.base).unwrap();
    let now = client.bring(&["token".into()], "play_store", "phone").await.unwrap();
    assert!(now.active && now.sources[0].source == "play_store");
    client.delete_account("phone").await.unwrap();
}

#[tokio::test]
async fn nobody_answers() {
    let (cloud, key) = (FakeCloud::start().await, AccountKey::generate());
    let mut pc = Device::new("PC", &cloud, &key);
    pc.session.client = CloudClient::new("http://127.0.0.1:1").unwrap();
    pc.restart();
    assert_eq!(pc.run(true, true).await.unwrap_err(), SyncHalt::Cloud(CloudFailure::offline()));
}

#[tokio::test]
async fn another_device_changed_something() {
    let cloud = FakeCloud::start().await;
    let client = CloudClient::new(&cloud.base).unwrap();
    let mut events = client.events("token").await.unwrap();
    for _ in 0..2 {
        cloud.tell();
        assert_eq!(events.next().await, Some(CloudNews::Changed));
    }
    cloud.state().active = false;
    assert_eq!(client.events("token").await.err().unwrap().status, 402);
}
