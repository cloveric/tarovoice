use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::cloud_client::{CloudClient, CloudFailure, RemoteRecord, SyncChange};
use crate::lexicon_sync::{LexiconSync, SyncState};
use crate::local_install::replace_file_atomically;
use crate::models::{AssociationRule, LexiconEntry};
use crate::store::LexiconStore;
use crate::sync_keys::{from_base64_url, to_base64_url, AccountKey, SyncCollection};

const STATE_FILE: &str = "sync.json";

/// Something that was copied on one of the owner's devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedClip {
    pub id: String,
    pub text: String,
    pub at: DateTime<Utc>,
    /// Name of the device.
    pub from: String,
}

impl SharedClip {
    /// 64 KB with everything around it.
    pub const LONGEST: usize = 60_000;
}

#[derive(Serialize, Deserialize)]
struct ClipValue {
    text: String,
    at: i64,
    from: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum SyncHalt {
    /// More than half of the words are gone here. Only the owner knows whether that was on purpose.
    #[error("{0} words deleted")]
    ManyDeleted(usize),
    #[error("words cannot be read")]
    Unreadable,
    #[error("words cannot be saved")]
    NotSaved,
    #[error(transparent)]
    Cloud(#[from] CloudFailure),
}

#[derive(Debug, Default)]
pub struct SyncOutcome {
    pub changed_lexicon: bool,
    /// Oldest first.
    pub clips: Vec<SharedClip>,
    pub removed_clips: HashSet<String>,
}

/// One device that is signed in. Hands copied text around.
#[derive(Clone)]
pub struct CloudSession {
    pub client: CloudClient,
    pub token: String,
    pub key: AccountKey,
    /// Its name.
    pub device: String,
}

impl CloudSession {
    fn read(&self, record: &RemoteRecord) -> Option<SharedClip> {
        let text = self.key.decrypt(&from_base64_url(record.blob.as_deref()?)?, SyncCollection::Clipboard, &record.id).ok()?;
        let value: ClipValue = serde_json::from_slice(&text).ok()?;
        Some(SharedClip { id: record.id.clone(), text: value.text, at: DateTime::from_timestamp_millis(value.at)?, from: value.from })
    }

    /// The last things that were copied, newest first.
    pub async fn clips(&self) -> Result<Vec<SharedClip>, CloudFailure> {
        let mut shelf = ClipShelf::default();
        shelf.refresh(self).await?;
        Ok(shelf.clips)
    }

    /// The same text again only moves to the front.
    pub async fn share(&self, text: &str) -> Result<SharedClip, CloudFailure> {
        let clip = SharedClip {
            id: self.key.record_id(SyncCollection::Clipboard, &[text]),
            text: text.into(),
            at: Utc::now(),
            from: self.device.clone(),
        };
        let value = ClipValue { text: clip.text.clone(), at: clip.at.timestamp_millis(), from: clip.from.clone() };
        let value = serde_json::to_vec(&value).expect("a clip is plain JSON");
        let blob = to_base64_url(&self.key.encrypt(&value, SyncCollection::Clipboard, &clip.id));
        self.push_clip(&clip.id, Some(blob)).await?;
        Ok(clip)
    }

    pub async fn remove(&self, id: &str) -> Result<(), CloudFailure> {
        self.push_clip(id, None).await
    }

    async fn push_clip(&self, id: &str, blob: Option<String>) -> Result<(), CloudFailure> {
        let change = SyncChange { collection: SyncCollection::Clipboard, id: id.into(), base: 0, blob };
        self.client.push(&[change], self.key.id(), &self.token).await?;
        Ok(())
    }
}

/// The last things that were copied on all devices, newest first. They are not kept on the disk.
#[derive(Clone, Debug, Default)]
pub struct ClipShelf {
    pub clips: Vec<SharedClip>,
    since: i64,
}

impl ClipShelf {
    /// Fetches only what is new since the last time.
    pub async fn refresh(&mut self, session: &CloudSession) -> Result<(), CloudFailure> {
        let (mut next, mut full) = (self.clone(), self.since == 0);
        loop {
            let page = session.client.pull(next.since, Some(SyncCollection::Clipboard), full && next.since > 0, &session.token).await?;
            if page.reset {
                next.clips.clear();
                full = true;
            }
            for record in &page.records {
                next.clips.retain(|clip| clip.id != record.id);
                if let Some(clip) = session.read(record) {
                    next.clips.insert(0, clip);
                }
            }
            next.since = page.seq;
            if !page.more {
                *self = next;
                return Ok(());
            }
        }
    }

    /// This device has just shared it.
    pub fn put(&mut self, clip: SharedClip) {
        self.clips.retain(|other| other.id != clip.id);
        self.clips.insert(0, clip);
    }
}

/// Brings the lexicon of this device and of the owner's other devices together.
pub struct SyncEngine {
    session: CloudSession,
    store: Arc<Mutex<LexiconStore>>,
    file: PathBuf,
    sync: LexiconSync,
    /// The owner said that the words may go everywhere.
    pub deletions_are_meant: bool,
}

impl SyncEngine {
    pub fn new(session: CloudSession, account_id: &str, store: Arc<Mutex<LexiconStore>>) -> Self {
        let (file, lost_words) = {
            let store = lock(&store);
            (store.data_directory.join(STATE_FILE), store.lost_words)
        };
        let account = format!("{account_id} {}", session.key.id());
        let state = fs::read(&file)
            .ok()
            .and_then(|saved| serde_json::from_slice(&saved).ok())
            .filter(|state: &SyncState| state.account == account)
            .unwrap_or_else(|| SyncState { account, ..SyncState::default() });
        let sync = LexiconSync { key: session.key.clone(), state };
        let mut engine = Self { session, store, file, sync, deletions_are_meant: false };
        if lost_words {
            engine.start_over();
        }
        engine
    }

    pub fn forget(data_directory: &Path) {
        let _ = fs::remove_file(data_directory.join(STATE_FILE));
    }

    fn save(&self) {
        let new = self.file.with_extension("json.new");
        let state = serde_json::to_vec(&self.sync.state).expect("the state is plain JSON");
        let _ = fs::write(&new, state).and_then(|()| replace_file_atomically(&new, &self.file));
    }

    /// Everything the server has comes back, and nothing is deleted there.
    pub fn start_over(&mut self) {
        self.sync.state = SyncState { account: std::mem::take(&mut self.sync.state.account), ..SyncState::default() };
        self.save();
    }

    /// Goes through all words again, for example after the owner had this off for a while.
    pub fn read_again(&mut self) {
        self.sync.state.since = 0;
        self.save();
    }

    /// `sends`: false after the membership ended. What is there can still be fetched for a while.
    pub async fn run(&mut self, lexicon: bool, sends: bool) -> Result<SyncOutcome, SyncHalt> {
        if lexicon && !lock(&self.store).can_read_words() {
            return Err(SyncHalt::Unreadable);
        }
        let mut outcome = self.fetch(lexicon).await?;
        if !lexicon || !sends {
            return Ok(outcome);
        }
        for _ in 0..8 {
            let (entries, rules) = {
                let store = lock(&self.store);
                (store.entries.clone(), store.associations.clone())
            };
            let outgoing = self.sync.outgoing(&entries, &rules);
            let deleted = outgoing.iter().filter(|o| o.digest.is_none()).count();
            if deleted > 20 && deleted * 2 > self.sync.state.known.len() && !self.deletions_are_meant {
                return Err(SyncHalt::ManyDeleted(deleted));
            }
            let mut conflicts = Vec::new();
            let mut next = &outgoing[..];
            while !next.is_empty() {
                let mut size = 0;
                let count = next.iter().take(200).take_while(|o| {
                    size += o.change.blob.as_ref().map_or(0, String::len) + 100;
                    size < 700_000
                });
                let part;
                (part, next) = next.split_at(count.count());
                let changes: Vec<SyncChange> = part.iter().map(|o| o.change.clone()).collect();
                let answer = self.session.client.push(&changes, self.session.key.id(), &self.session.token).await?;
                conflicts.extend(self.sync.sent(part, answer));
                self.save();
            }
            self.deletions_are_meant = false;
            if conflicts.is_empty() {
                break;
            }
            outcome.changed_lexicon |= self.take(&conflicts)?;
        }
        Ok(outcome)
    }

    async fn fetch(&mut self, lexicon: bool) -> Result<SyncOutcome, SyncHalt> {
        let mut outcome = SyncOutcome::default();
        let before = self.sync.state.since;
        // Only remembered at the end: a download that broke off starts again, or it would forget what was missing.
        let (mut since, mut first, mut full) = (before, true, before == 0);
        // A full download also shows what is missing.
        let mut seen = (before == 0 && !self.sync.state.known.is_empty()).then(HashSet::new);
        loop {
            let page = self.session.client.pull(since, None, full && since > 0, &self.session.token).await?;
            // The start once more instead of the next page. That could go on for ever.
            if page.reset && !first {
                return Err(CloudFailure { status: 0, code: "reset".into() }.into());
            }
            first = false;
            if page.reset {
                (seen, full) = (Some(HashSet::new()), true);
            }
            if let Some(seen) = &mut seen {
                seen.extend(page.records.iter().map(|r| r.id.clone()));
            }
            if lexicon {
                outcome.changed_lexicon |= self.take(&page.records)?;
            }
            for record in page.records.iter().filter(|r| r.collection == SyncCollection::Clipboard.as_str()) {
                match self.session.read(record) {
                    Some(clip) => outcome.clips.push(clip),
                    None => drop(outcome.removed_clips.insert(record.id.clone())),
                }
            }
            since = page.seq;
            if !page.more {
                break;
            }
        }
        self.sync.state.since = since;
        if let Some(seen) = seen {
            // The server is older than what this device saw, for instance after a backup was put back. That deletes nothing here.
            if since < before {
                self.sync.state.known.retain(|id, _| seen.contains(id));
            }
            if lexicon {
                outcome.changed_lexicon |= self.change(|sync, entries, rules| sync.keep_only(&seen, entries, rules))?;
            }
        }
        self.save();
        Ok(outcome)
    }

    fn take(&mut self, records: &[RemoteRecord]) -> Result<bool, SyncHalt> {
        if records.iter().all(|r| r.collection != SyncCollection::Lexicon.as_str()) {
            return Ok(false);
        }
        self.change(|sync, entries, rules| sync.take(records, entries, rules))
    }

    /// The words first, then the note that they are here. The other way round one could get lost.
    fn change(
        &mut self,
        edit: impl FnOnce(&mut LexiconSync, &mut Vec<LexiconEntry>, &mut Vec<AssociationRule>) -> bool,
    ) -> Result<bool, SyncHalt> {
        let mut store = lock(&self.store);
        let (mut next, mut entries, mut rules) = (self.sync.clone(), store.entries.clone(), store.associations.clone());
        let changed = edit(&mut next, &mut entries, &mut rules);
        if changed && !store.take_synced(entries, rules) {
            return Err(SyncHalt::NotSaved);
        }
        self.sync = next;
        Ok(changed)
    }
}

fn lock(store: &Mutex<LexiconStore>) -> MutexGuard<'_, LexiconStore> {
    store.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
