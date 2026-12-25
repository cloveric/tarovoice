use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::cloud_client::{Pushed, RemoteRecord, SyncChange};
use crate::models::{AssociationRule, AssociationSource, LexiconCategory, LexiconEntry};
use crate::store::LexiconStore;
use crate::sync_keys::{from_base64_url, to_base64_url, AccountKey, SyncCollection};

/// Letter by letter like Swift, so that every device gives a word the same number. `str::to_lowercase` treats a final Σ differently.
fn lowercase(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// A term or a continuation, the way it travels. How often it was used stays on each device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct LexiconValue {
    kind: String,
    enabled: bool,
    category: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    term: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aliases: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    learned: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rejected: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pinned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    trigger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggestion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weight: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
}

fn union(a: &Option<Vec<String>>, b: &Option<Vec<String>>) -> Vec<String> {
    let mut seen = HashSet::new();
    a.iter().chain(b).flatten().filter(|name| seen.insert(lowercase(name))).cloned().collect()
}

impl LexiconValue {
    /// The same on every device, so that one word has one record.
    fn record_id(&self, key: &AccountKey) -> Option<String> {
        let id = |name: &[&str]| Some(key.record_id(SyncCollection::Lexicon, name));
        match (self.kind.as_str(), &self.term, &self.trigger, &self.suggestion) {
            ("term", Some(term), ..) if !term.is_empty() => id(&["term", &lowercase(term)]),
            ("rule", _, Some(trigger), Some(suggestion)) if !trigger.is_empty() => id(&["rule", &lowercase(trigger), suggestion]),
            _ => None,
        }
    }

    fn json(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a value is plain JSON")
    }

    fn digest(&self) -> String {
        to_base64_url(&Sha256::digest(self.json())[..12])
    }

    /// Both sides changed. Names for a word come together; the rest is as `self` has it, or as the others have it when this device just joined.
    fn merged(&self, other: &Self, joining: bool) -> Self {
        let mut out = if joining { other.clone() } else { self.clone() };
        if self.kind != "term" {
            return out;
        }
        let (learned, rejected) = (union(&self.learned, &other.learned), union(&self.rejected, &other.rejected));
        // A name that was learned here and taken back there is gone.
        let lower = |names: &[String]| names.iter().map(|name| lowercase(name)).collect::<HashSet<_>>();
        let gone: HashSet<String> = &lower(&rejected) & &lower(&learned);
        let left = |names: Vec<String>| names.into_iter().filter(|name| !gone.contains(&lowercase(name))).collect();
        out.aliases = Some(left(union(&self.aliases, &other.aliases)));
        out.learned = Some(left(learned));
        out.rejected = Some(rejected);
        if joining {
            out.pinned = Some(self.pinned == Some(true) || other.pinned == Some(true));
            if other.note.as_deref().unwrap_or_default().is_empty() {
                out.note = self.note.clone();
            }
        }
        out
    }
}

impl From<&LexiconEntry> for LexiconValue {
    fn from(entry: &LexiconEntry) -> Self {
        Self {
            kind: "term".into(),
            enabled: entry.enabled,
            category: entry.category.as_str().into(),
            term: Some(entry.term.clone()),
            aliases: Some(entry.aliases.clone()),
            learned: Some(entry.history_aliases.clone()),
            rejected: Some(entry.rejected_aliases.clone()),
            pinned: Some(entry.pinned),
            note: Some(entry.note.clone()),
            ..Self::default()
        }
    }
}

impl From<&AssociationRule> for LexiconValue {
    fn from(rule: &AssociationRule) -> Self {
        Self {
            kind: "rule".into(),
            enabled: rule.enabled,
            category: rule.category.clone(),
            trigger: Some(rule.trigger.clone()),
            suggestion: Some(rule.suggestion.clone()),
            weight: Some(rule.weight),
            source: Some(rule.source.as_str().into()),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Item {
    Entry(LexiconEntry),
    Rule(AssociationRule),
}

impl Item {
    fn value(&self) -> LexiconValue {
        match self {
            Self::Entry(entry) => entry.into(),
            Self::Rule(rule) => rule.into(),
        }
    }

    fn id(&self) -> Uuid {
        match self {
            Self::Entry(entry) => entry.id,
            Self::Rule(rule) => rule.id,
        }
    }

    fn new(value: &LexiconValue, old: Option<&Item>) -> Option<Self> {
        match (value.kind.as_str(), &value.term, &value.trigger, &value.suggestion) {
            ("term", Some(term), ..) => {
                let (id, frequency, last_used_at) = match old {
                    Some(Self::Entry(old)) => (old.id, old.frequency, old.last_used_at),
                    _ => (Uuid::new_v4(), 1, None),
                };
                let mut entry = LexiconEntry::with_options(
                    id,
                    term.as_str(),
                    LexiconCategory::from_raw(&value.category).unwrap_or(LexiconCategory::Custom),
                    value.aliases.clone().unwrap_or_default(),
                    frequency,
                    last_used_at,
                    value.pinned.unwrap_or_default(),
                    value.enabled,
                    value.note.as_deref().unwrap_or_default(),
                );
                entry.history_aliases = value.learned.clone().unwrap_or_default();
                entry.rejected_aliases = value.rejected.clone().unwrap_or_default();
                Some(Self::Entry(entry))
            }
            ("rule", _, Some(trigger), Some(suggestion)) => Some(Self::Rule(AssociationRule::with_options(
                old.map_or_else(Uuid::new_v4, Item::id),
                trigger.as_str(),
                suggestion.as_str(),
                value.category.as_str(),
                value.weight.unwrap_or(10),
                value.enabled,
                value.source.as_deref().and_then(AssociationSource::from_raw).unwrap_or(AssociationSource::Custom),
            ))),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Known {
    seq: i64,
    /// Of the word as it is here. Empty: has to be sent. "?": made by a newer version, left alone.
    digest: String,
}

/// What this device and the server have agreed on. Holds no words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SyncState {
    pub account: String,
    pub since: i64,
    pub known: HashMap<String, Known>,
}

pub(crate) struct Outgoing {
    pub change: SyncChange,
    /// `None`: a deletion.
    pub digest: Option<String>,
}

/// Compares the lexicon with what was agreed, and brings both together. No network in here.
#[derive(Clone)]
pub(crate) struct LexiconSync {
    pub key: AccountKey,
    pub state: SyncState,
}

impl LexiconSync {
    fn items(&self, entries: &[LexiconEntry], rules: &[AssociationRule]) -> HashMap<String, Item> {
        let mut all = HashMap::new();
        for item in entries.iter().cloned().map(Item::Entry).chain(rules.iter().cloned().map(Item::Rule)) {
            if let Some(id) = item.value().record_id(&self.key) {
                // Of two entries for one word the first is the one that travels.
                all.entry(id).or_insert(item);
            }
        }
        all
    }

    fn read(&self, blob: &str, id: &str) -> Option<LexiconValue> {
        let text = self.key.decrypt(&from_base64_url(blob)?, SyncCollection::Lexicon, id).ok()?;
        serde_json::from_slice(&text).ok().filter(|value: &LexiconValue| value.record_id(&self.key).as_deref() == Some(id))
    }

    /// Takes in what other devices changed. False when nothing is different here.
    pub fn take(&mut self, records: &[RemoteRecord], entries: &mut Vec<LexiconEntry>, rules: &mut Vec<AssociationRule>) -> bool {
        let records: Vec<&RemoteRecord> = records
            .iter()
            .filter(|r| r.collection == SyncCollection::Lexicon.as_str() && self.state.known.get(&r.id).is_none_or(|k| k.seq != r.seq))
            .collect();
        if records.is_empty() {
            return false;
        }
        let local = self.items(entries, rules);
        let mut changes: HashMap<String, Option<Item>> = HashMap::new();
        let mut seeds: Option<HashSet<String>> = None;
        for record in records {
            let (id, seq) = (&record.id, record.seq);
            let here = match changes.get(id) {
                Some(changed) => changed.clone(),
                None => local.get(id).cloned(),
            };
            let known = self.state.known.get(id).cloned();
            let digest = here.as_ref().map(|item| item.value().digest());
            let untouched = digest.as_ref() == known.as_ref().map(|k| &k.digest);
            let Some(blob) = &record.blob else {
                if let (Some(digest), false) = (&digest, untouched) {
                    // Changed here, deleted there: the change wins. Words that came with the app say nothing.
                    if known.is_none() && seeds.get_or_insert_with(seed_digests).contains(digest) {
                        changes.insert(id.clone(), None);
                        continue;
                    }
                    self.state.known.insert(id.clone(), Known { seq, digest: String::new() });
                } else {
                    if here.is_some() {
                        changes.insert(id.clone(), None);
                    }
                    self.state.known.remove(id);
                }
                continue;
            };
            let Some(new) = self.read(blob, id).and_then(|theirs| Item::new(&theirs, here.as_ref())) else {
                self.state.known.insert(id.clone(), Known { seq, digest: "?".into() });
                continue;
            };
            let value = new.value();
            let (item, digest) = match here {
                Some(here) if !untouched => {
                    let both = Item::new(&here.value().merged(&value, known.is_none()), Some(&here)).unwrap_or(here);
                    let digest = if both.value() == value { value.digest() } else { String::new() };
                    (both, digest)
                }
                // Also when it was deleted here and changed there.
                _ => (new, value.digest()),
            };
            changes.insert(id.clone(), Some(item));
            self.state.known.insert(id.clone(), Known { seq, digest });
        }
        apply(changes, &local, entries, rules)
    }

    /// After a full download: what the server no longer has was deleted while this device was away.
    pub fn keep_only(&mut self, seen: &HashSet<String>, entries: &mut Vec<LexiconEntry>, rules: &mut Vec<AssociationRule>) -> bool {
        let local = self.items(entries, rules);
        let mut changes = HashMap::new();
        self.state.known.retain(|id, known| {
            if seen.contains(id) {
                return true;
            }
            if local.get(id).is_some_and(|here| here.value().digest() == known.digest) {
                changes.insert(id.clone(), None);
            }
            false
        });
        apply(changes, &local, entries, rules)
    }

    /// What changed here since both sides agreed.
    pub fn outgoing(&self, entries: &[LexiconEntry], rules: &[AssociationRule]) -> Vec<Outgoing> {
        /// One word with a very long note or very many names.
        const LARGEST: usize = 8 * 1024;
        let local = self.items(entries, rules);
        let mut out = Vec::new();
        let mut add = |id: &str, base, blob, digest| {
            out.push(Outgoing { change: SyncChange { collection: SyncCollection::Lexicon, id: id.into(), base, blob }, digest });
        };
        for (id, item) in &local {
            let (value, known) = (item.value(), self.state.known.get(id));
            let digest = value.digest();
            if known.is_some_and(|k| k.digest == digest) {
                continue;
            }
            let blob = self.key.encrypt(&value.json(), SyncCollection::Lexicon, id);
            if blob.len() <= LARGEST {
                add(id, known.map_or(0, |k| k.seq), Some(to_base64_url(&blob)), Some(digest));
            }
        }
        for (id, known) in &self.state.known {
            if !local.contains_key(id) && known.digest != "?" {
                add(id, known.seq, None, None);
            }
        }
        out.sort_by(|a, b| a.change.id.cmp(&b.change.id));
        out
    }

    /// Notes what the server took, and returns what it refused because another device was faster.
    pub fn sent(&mut self, outgoing: &[Outgoing], answer: Pushed) -> Vec<RemoteRecord> {
        let digests: HashMap<&str, &Option<String>> = outgoing.iter().map(|o| (o.change.id.as_str(), &o.digest)).collect();
        let (mut taken, mut conflicts) = (0, Vec::new());
        for result in answer.results {
            conflicts.extend(result.conflict);
            let (Some(seq), Some(digest)) = (result.seq, digests.get(result.id.as_str())) else { continue };
            taken += 1;
            match digest {
                Some(digest) => self.state.known.insert(result.id, Known { seq, digest: digest.clone() }),
                None => self.state.known.remove(&result.id),
            };
        }
        // Nobody else sent anything in between, so there is nothing to fetch.
        if answer.seq == self.state.since + taken {
            self.state.since = answer.seq;
        }
        conflicts
    }
}

fn seed_digests() -> HashSet<String> {
    let entries = LexiconStore::default_entries().into_iter().map(Item::Entry);
    let rules = LexiconStore::default_associations().into_iter().map(Item::Rule);
    entries.chain(rules).map(|item| item.value().digest()).collect()
}

fn apply(
    mut changes: HashMap<String, Option<Item>>,
    local: &HashMap<String, Item>,
    entries: &mut Vec<LexiconEntry>,
    rules: &mut Vec<AssociationRule>,
) -> bool {
    changes.retain(|id, item| item.as_ref() != local.get(id));
    if changes.is_empty() {
        return false;
    }
    let (mut new_entries, mut new_rules) = (HashMap::new(), HashMap::new());
    let (mut added_entries, mut added_rules) = (Vec::new(), Vec::new());
    for (id, item) in changes {
        match (local.get(&id), item) {
            (Some(Item::Entry(old)), Some(Item::Entry(entry))) => drop(new_entries.insert(old.id, Some(entry))),
            (Some(Item::Entry(old)), _) => drop(new_entries.insert(old.id, None)),
            (Some(Item::Rule(old)), Some(Item::Rule(rule))) => drop(new_rules.insert(old.id, Some(rule))),
            (Some(Item::Rule(old)), _) => drop(new_rules.insert(old.id, None)),
            (None, Some(Item::Entry(entry))) => added_entries.push(entry),
            (None, Some(Item::Rule(rule))) => added_rules.push(rule),
            (None, None) => {}
        }
    }
    *entries = entries.drain(..).filter_map(|old| new_entries.remove(&old.id).unwrap_or(Some(old))).collect();
    *rules = rules.drain(..).filter_map(|old| new_rules.remove(&old.id).unwrap_or(Some(old))).collect();
    added_entries.sort_by(|a, b| a.term.cmp(&b.term));
    added_rules.sort_by(|a, b| (&a.trigger, &a.suggestion).cmp(&(&b.trigger, &b.suggestion)));
    entries.extend(added_entries);
    rules.extend(added_rules);
    true
}
