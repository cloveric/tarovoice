use qingyu_core::{to_base64_url, LexiconEntry, PairingOffer, SyncDevice, SyncPlatform};
use qingyu_platform::{ClipboardMark, MemoryClipboard};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

#[path = "../../qingyu-core/src/fake_cloud.rs"]
mod fake_cloud;
use fake_cloud::FakeCloud;

/// This computer and the owner's phone.
struct Bench {
    cloud: FakeCloud,
    member: MemberAccount,
    store: Arc<Mutex<LexiconStore>>,
    clipboard: Arc<MemoryClipboard>,
    vault: MemberVault,
    phone: CloudSession,
    phone_words: Arc<Mutex<LexiconStore>>,
    phone_engine: SyncEngine,
    folder: PathBuf,
}

impl Bench {
    async fn new() -> Self {
        let cloud = FakeCloud::start().await;
        let folder = std::env::temp_dir().join(format!("qingyu-member-{}", uuid::Uuid::new_v4().simple()));
        let words = |name: &str| Arc::new(Mutex::new(LexiconStore::open(Some(folder.join(name)), false)));
        let (store, phone_words) = (words("pc"), words("phone"));
        let (clipboard, vault) = (Arc::new(MemoryClipboard::default()), MemberVault::memory());
        let phone = CloudSession {
            client: CloudClient::new(&cloud.base).unwrap(),
            token: "phone".into(),
            key: AccountKey::generate(),
            device: "iPhone".into(),
        };
        Self {
            member: account(&store, &cloud.base, &vault, &clipboard),
            phone_engine: SyncEngine::new(phone.clone(), "account", phone_words.clone()),
            cloud,
            store,
            clipboard,
            vault,
            phone,
            phone_words,
            folder,
        }
    }

    fn sign_in(&self) {
        self.member.signed_in(MemberLogin {
            token: "token".into(),
            account_id: "account".into(),
            device_id: "this".into(),
            key: to_base64_url(self.phone.key.bytes()),
        });
    }

    async fn teach(&mut self, words: &[&str]) {
        for word in words {
            lock(&self.phone_words).upsert_entry(LexiconEntry::new(*word));
        }
        self.phone_engine.run(true, true).await.unwrap();
        self.cloud.tell();
    }

    fn knows(&self, word: &str) -> bool {
        lock(&self.store).entries.iter().any(|entry| entry.term == word)
    }

    fn pay(&self, paid: bool) {
        let mut state = self.cloud.state();
        (state.active, state.readable) = (paid, paid);
    }

    fn asked(&self, request: &str) -> usize {
        self.cloud.count(request)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.member.stop();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn account(store: &Arc<Mutex<LexiconStore>>, server: &str, vault: &MemberVault, clipboard: &Arc<MemoryClipboard>) -> MemberAccount {
    let pause = Duration::from_millis(20);
    MemberAccount::with_pause(store.clone(), Handle::current(), Some(server.into()), vault.clone(), Some(clipboard.clone()), || {}, pause)
}

#[track_caller]
fn wait(what: &str, mut condition: impl FnMut() -> bool) -> impl std::future::Future<Output = ()> {
    let (from, what) = (std::panic::Location::caller(), what.to_string());
    let done = move || condition();
    async move {
        let (end, mut done) = (Instant::now() + Duration::from_secs(12), done);
        while !done() {
            assert!(Instant::now() < end, "{what} ({from})");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn words_go_both_ways_until_the_owner_signs_out() {
    let mut bench = Bench::new().await;
    bench.sign_in();
    wait("in step", || bench.member.view().last_sync.is_some()).await;
    assert!(bench.member.view().is_active());
    let seen = lock(&bench.store).synced_changes;
    bench.teach(&["云栖木"]).await;
    wait("a word from the phone", || bench.knows("云栖木")).await;
    assert!(lock(&bench.store).synced_changes > seen, "the interface has to notice");

    lock(&bench.store).upsert_entry(LexiconEntry::new("TaroBird"));
    bench.member.sync_soon();
    wait("sent", || bench.asked("POST /v1/sync") > 1).await;
    wait("quiet", || !bench.member.view().syncing).await;
    bench.phone_engine.run(true, true).await.unwrap();
    assert!(lock(&bench.phone_words).entries.iter().any(|entry| entry.term == "TaroBird"));

    // A new start needs nothing but the login that was kept.
    bench.member.stop();
    bench.member = account(&bench.store, &bench.cloud.base, &bench.vault, &bench.clipboard);
    bench.member.start();
    wait("signed in again", || bench.member.view().last_sync.is_some()).await;

    bench.member.sign_out();
    assert_eq!(bench.member.view().phase, MemberPhase::SignedOut);
    assert!(bench.vault.read().is_none() && !bench.folder.join("pc").join(MARKER_FILE).exists() && bench.knows("云栖木"));
    wait("off the list of devices", || bench.asked("DELETE /v1/devices/this") == 1).await;
    let asked = bench.cloud.state().requests.len();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(bench.cloud.state().requests.len(), asked, "nothing is asked any more");
}

/// Without a membership the server answers 402, and once that made hundreds of requests a minute.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_membership_the_server_is_left_in_peace() {
    let bench = Bench::new().await;
    bench.pay(false);
    bench.sign_in();
    tokio::time::sleep(Duration::from_millis(900)).await;
    // 20, 40, 80 … ms apart.
    let asked = bench.cloud.state().requests.clone();
    assert!((2..=7).contains(&asked.len()) && asked.iter().all(|request| request == "GET /v1/me"), "{asked:?}");
    let view = bench.member.view();
    assert!(view.problem.is_none() && view.last_sync.is_none() && !view.is_active());

    // Bought on the phone: everything follows at once instead of after the long pause.
    bench.pay(true);
    bench.member.refresh();
    wait("listening", || bench.asked("GET /v1/events") == 1).await;
    assert!(bench.member.view().is_active());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_sync_is_not_tried_again_at_once() {
    let bench = Bench::new().await;
    bench.cloud.state().answer = Some(|request, _| (request == "GET /v1/sync").then(|| (402, serde_json::json!({ "error": "membership_required" }))));
    bench.sign_in();
    wait("refused", || bench.asked("GET /v1/sync") > 0).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(bench.cloud.state().requests.len() <= 8, "{:?}", bench.cloud.state().requests);
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_on_the_phone() {
    let bench = Bench::new().await;
    bench.sign_in();
    wait("in step", || bench.member.view().last_sync.is_some()).await;
    bench.cloud.state().answer = Some(|_, _| Some((401, serde_json::json!({ "error": "unauthorized" }))));
    bench.cloud.tell();
    wait("signed out", || bench.member.view().phase == MemberPhase::SignedOut).await;
    assert_eq!(bench.member.view().problem, Some(MemberProblem::SignedOutElsewhere));
    assert!(bench.vault.read().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_login_that_is_gone_is_said() {
    let mut bench = Bench::new().await;
    bench.sign_in();
    bench.member.stop();
    bench.member = account(&bench.store, &bench.cloud.base, &MemberVault::memory(), &bench.clipboard);
    bench.member.start();
    wait("said", || bench.member.view().problem == Some(MemberProblem::NoCredentials)).await;
    assert_eq!(bench.member.view().phase, MemberPhase::SignedOut);
}

#[tokio::test(flavor = "multi_thread")]
async fn many_missing_words_are_asked_about() {
    let mut bench = Bench::new().await;
    let words: Vec<String> = (0..40).map(|n| format!("词{n}")).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    bench.teach(&words).await;
    bench.sign_in();
    wait("all there", || bench.knows("词39")).await;
    let lose = |bench: &Bench| {
        let mut store = lock(&bench.store);
        for id in store.entries.iter().filter(|e| e.term.starts_with('词')).map(|e| e.id).collect::<Vec<_>>() {
            store.delete_entry(id);
        }
    };
    wait("quiet", || !bench.member.view().syncing).await;
    lose(&bench);
    bench.member.sync_soon();
    wait("asked", || bench.member.view().deleted_words == Some(40)).await;
    bench.member.answer_deleted_words(false);
    wait("back again", || bench.knows("词0") && bench.knows("词39")).await;
    assert_eq!(bench.member.view().deleted_words, None);

    wait("quiet", || !bench.member.view().syncing).await;
    lose(&bench);
    bench.member.sync_soon();
    wait("asked again", || bench.member.view().deleted_words == Some(40)).await;
    bench.member.answer_deleted_words(true);
    wait("deleted everywhere", || bench.cloud.state().records.values().filter(|r| r.collection == "lexicon" && r.blob.is_none()).count() >= 40).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn copied_text_is_shared_only_when_the_owner_wants_it() {
    let bench = Bench::new().await;
    bench.phone.share("from last week").await.unwrap();
    bench.sign_in();
    wait("in step", || bench.member.view().last_sync.is_some()).await;
    bench.clipboard.copy("before", ClipboardMark::None, "word.exe");
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(bench.member.view().clips.is_empty() && bench.cloud.state().records.len() == 1);

    lock(&bench.store).settings.sync_clipboard = true;
    bench.member.settings_changed();
    wait("the list", || bench.member.view().clips.len() == 1).await;
    assert_eq!(bench.clipboard.text().as_deref(), Some("before"), "what was there is only listed");
    bench.clipboard.copy("copied here", ClipboardMark::None, "word.exe");
    wait("shared", || bench.member.view().clips.first().is_some_and(|clip| clip.text == "copied here")).await;
    assert!(bench.phone.clips().await.unwrap().iter().any(|clip| clip.text == "copied here"));

    tokio::time::sleep(Duration::from_millis(20)).await;
    bench.phone.share("copied on the phone").await.unwrap();
    bench.cloud.tell();
    wait("ready to paste", || bench.clipboard.text().as_deref() == Some("copied on the phone")).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(bench.cloud.state().records.len(), 3, "it is not sent back");

    let clip = bench.member.view().clips.iter().find(|clip| clip.text == "copied here").unwrap().clone();
    bench.member.copy(&clip);
    wait("copied again", || bench.clipboard.text().as_deref() == Some("copied here")).await;
    bench.member.remove(&clip);
    assert_eq!(bench.member.view().clips.len(), 2);

    lock(&bench.store).settings.sync_clipboard = false;
    bench.member.settings_changed();
    wait("no list", || bench.member.view().clips.is_empty()).await;
}

/// Against a real 清语 Cloud with a phone that lets this computer in: `QINGYU_CLOUD_TEST=http://127.0.0.1:PORT` and see
/// tarovoice-cloud/test/phone.ts.
#[tokio::test(flavor = "multi_thread")]
async fn live_from_signing_in_to_being_removed() {
    let Ok(server) = std::env::var("QINGYU_CLOUD_TEST") else { return };
    let phone = |what: &str, text: &str| {
        let host = server.trim_start_matches("http://").to_string();
        let head = format!("POST /phone/{what} HTTP/1.1\r\nHost: {host}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
        async move {
            let mut stream = tokio::net::TcpStream::connect(&host).await.unwrap();
            stream.write_all(head.as_bytes()).await.unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).await.unwrap();
            assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
            answer
        }
    };
    let folder = std::env::temp_dir().join(format!("qingyu-live-{}", uuid::Uuid::new_v4().simple()));
    let store = Arc::new(Mutex::new(LexiconStore::open(Some(folder.clone()), false)));
    lock(&store).settings.sync_clipboard = true;
    let (clipboard, vault) = (Arc::new(MemoryClipboard::default()), MemberVault::memory());
    let member = MemberAccount::new(store.clone(), Handle::current(), Some(server.clone()), vault.clone(), Some(clipboard.clone()), || {});

    let client = CloudClient::new(&server).unwrap();
    let offer = PairingOffer::new(SyncDevice::new("Windows PC", SyncPlatform::Windows));
    let pairing = client.start_pairing(&offer.request().unwrap()).await.unwrap();
    assert!(client.claim(&pairing).await.unwrap().is_none());
    phone("allow", &offer.code).await;
    let claim = client.claim(&pairing).await.unwrap().unwrap();
    let key = offer.receive(&from_base64_url(&claim.sealed).unwrap(), &claim.account_id).unwrap();
    member.signed_in(MemberLogin {
        token: claim.device_token,
        account_id: claim.account_id,
        device_id: claim.device_id,
        key: to_base64_url(key.bytes()),
    });
    wait("signed in", || member.view().member.is_some()).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let view = member.view();
    assert!(!view.is_active() && view.problem.is_none() && view.last_sync.is_none(), "nothing is shared without a membership");

    phone("subscribe", "").await;
    member.refresh();
    wait("a membership", || member.view().is_active() && member.view().last_sync.is_some()).await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    let began = Instant::now();
    phone("teach", "云栖木").await;
    wait("a word from the phone", || lock(&store).entries.iter().any(|entry| entry.term == "云栖木")).await;
    let word = began.elapsed();
    lock(&store).upsert_entry(LexiconEntry { aliases: vec!["塔罗鸟".into()], ..LexiconEntry::new("TaroBird") });
    member.sync_soon();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let known = phone("words", "").await;
    assert!(known.contains("TaroBird") && known.contains("塔罗鸟"), "{known}");

    let began = Instant::now();
    phone("copy", "手机上复制的").await;
    wait("ready to paste", || clipboard.text().as_deref() == Some("手机上复制的")).await;
    println!("word {word:?}, clip {:?}", began.elapsed());
    clipboard.copy("电脑上复制的", ClipboardMark::None, "word.exe");
    wait("shared", || member.view().clips.first().is_some_and(|clip| clip.text == "电脑上复制的")).await;
    assert!(phone("clips", "").await.contains("电脑上复制的"));

    phone("remove", "").await;
    wait("signed out", || member.view().phase == MemberPhase::SignedOut).await;
    assert_eq!(member.view().problem, Some(MemberProblem::SignedOutElsewhere));
    assert!(vault.read().is_none() && lock(&store).entries.iter().any(|entry| entry.term == "云栖木"), "the words stay");
    let _ = fs::remove_dir_all(folder);
}
