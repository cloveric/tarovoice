use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common_words::CommonWords;
use crate::diff::TextDiff;
use crate::history::Correction;
use crate::models::{iso8601_utc, HistoryRecord, LexiconCategory, LexiconEntry};
use crate::pinyin::PinyinHelper;
use crate::sound_alike::{distance, edits, letters, same};
use crate::edit_learning::{looks_odd, EditPair};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LearnedState {
    /// Seen once. Too ordinary to act on yet.
    Waiting,
    Learned,
    /// Taken back by the owner. Never learned again.
    Undone,
    /// An odd-looking rule the owner wants to keep.
    Confirmed,
}

/// One correction that automatic learning has seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnedCorrection {
    pub id: Uuid,
    pub from: String,
    pub to: String,
    pub count: u32,
    pub state: LearnedState,
    #[serde(with = "iso8601_utc")]
    pub first_seen: DateTime<Utc>,
    #[serde(with = "iso8601_utc")]
    pub last_seen: DateTime<Utc>,
    #[serde(default)]
    pub added_entry: bool,
    #[serde(default, rename = "entryID", skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_term: Option<String>,
    /// The model saw nothing worth remembering. Kept for a second correction, but no reason to ask.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub declined: bool,
}

impl LearnedCorrection {
    fn new(from: &str, to: &str, state: LearnedState) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            from: from.into(),
            to: to.into(),
            count: 1,
            state,
            first_seen: now,
            last_seen: now,
            added_entry: false,
            entry_id: None,
            previous_term: None,
            declined: false,
        }
    }

    fn is(&self, from: &str, to: &str) -> bool {
        same(&self.from, from) && same(&self.to, to)
    }
}

/// What automatic learning works on: the lexicon and the record of what it has seen, newest first.
#[derive(Clone, Default)]
pub struct Learning {
    pub entries: Vec<LexiconEntry>,
    pub log: Vec<LearnedCorrection>,
}

impl Learning {
    /// Applies what the owner just corrected. Returns only what changed the lexicon.
    /// A word that is ordinary, or was cut off by sending, needs the same correction twice.
    /// `with_model`: ordinary words are left to the polish model instead of being replaced everywhere.
    pub fn learn(&mut self, pairs: &[EditPair], hasty: bool, with_model: bool) -> Vec<LearnedCorrection> {
        let mut news = Vec::new();
        for pair in pairs {
            if let Some(wrong) = &pair.replacing {
                // Stage both changes so a conflict cannot erase the old rule.
                let mut revised = self.clone();
                if !revised.retire(&pair.from, wrong)
                    || revised.log.iter().any(|i| i.state == LearnedState::Undone && i.is(&pair.from, &pair.to))
                    || revised.entries.iter().any(|e| same(&e.term, &pair.to) && e.rejected_aliases.iter().any(|a| same(a, &pair.from)))
                { continue; }
                let mut item = LearnedCorrection::new(&pair.from, &pair.to, LearnedState::Waiting);
                if revised.teach(&mut item, false) {
                    revised.log.retain(|i| !i.is(&pair.from, &pair.to));
                    revised.log.insert(0, item.clone());
                    *self = revised;
                    news.push(item);
                }
                continue;
            }
            if pair.reverts {
                if self.retire(&pair.to, &pair.from) {
                    news.push(LearnedCorrection::new(&pair.to, &pair.from, LearnedState::Undone));
                    continue;
                }
                let Some(entry) = self.entries.iter_mut().find(|e| same(&e.term, &pair.from)) else { continue };
                if entry.rejected_aliases.iter().any(|a| same(a, &pair.to)) {
                    continue;
                }
                reject(entry, &pair.to);
                news.push(LearnedCorrection::new(&pair.to, &entry.term, LearnedState::Undone));
                for item in self.log.iter_mut().filter(|i| i.is(&pair.to, &pair.from)) {
                    item.state = LearnedState::Undone;
                }
                continue;
            }
            if self.entries.iter().any(|e| same(&e.term, &pair.to) && e.rejected_aliases.iter().any(|a| same(a, &pair.from)))
                || self.log.iter().any(|i| i.state == LearnedState::Undone && i.is(&pair.from, &pair.to))
            {
                continue;
            }
            let at = self.log.iter().position(|i| same(&i.from, &pair.from) && i.to == pair.to);
            let mut item = match at {
                Some(at) => self.log[at].clone(),
                None => LearnedCorrection { count: 0, ..LearnedCorrection::new(&pair.from, &pair.to, LearnedState::Waiting) },
            };
            // The rule was deleted from the lexicon since. A new correction counts from the start.
            if item.state == LearnedState::Learned
                && !self.entries.iter().any(|e| same(&e.term, &pair.to) && e.aliases.iter().chain(&e.heard_as).any(|a| same(a, &pair.from)))
            {
                (item.state, item.count) = (LearnedState::Waiting, 0);
            }
            // Undone once means never again. The owner can still add it by hand.
            if item.state != LearnedState::Waiting {
                continue;
            }
            item.count += 1;
            item.last_seen = Utc::now();
            item.declined = pair.declined;
            let known = self.entries.iter().any(|e| e.term == pair.to);
            if (item.count > 1 || pair.certain && (!hasty || known || crate::edit_learning::complete_name_change(pair))) && self.teach(&mut item, pair.ordinary && with_model) {
                news.push(item.clone());
            }
            if let Some(at) = at {
                self.log.remove(at);
            }
            self.log.insert(0, item);
        }
        news
    }

    /// Only the rule involved in this edit is superseded. Do not keep a typo
    /// created by the app as a free-standing recognition hint.
    fn retire(&mut self, alias: &str, term: &str) -> bool {
        let Some(at) = self.entries.iter().position(|e| e.enabled && e.term == term
            && e.history_aliases.iter().any(|a| a == alias)) else { return false };
        let entry = &mut self.entries[at];
        let owned = self.log.iter().any(|i| i.added_entry && i.entry_id == Some(entry.id) && same(&i.to, term));
        for item in self.log.iter_mut().filter(|i| i.is(alias, term)) { item.state = LearnedState::Undone; }
        reject(entry, alias);
        if owned && entry.category == LexiconCategory::Custom && !entry.pinned && entry.note.is_empty()
            && entry.aliases.is_empty() && entry.heard_as.is_empty() { self.entries.remove(at); }
        true
    }

    fn teach(&mut self, item: &mut LearnedCorrection, noted_only: bool) -> bool {
        let target = self.entries.iter().find(|e| same(&e.term, &item.to));
        let old = target.map(|e| e.term.clone());
        let spelling = match target {
            Some(e) if noted_only || !Correction::can_refine(e) => e.term.clone(),
            _ => item.to.clone(),
        };
        let covered = target.is_some_and(|e| e.enabled && e.term == item.to &&
            e.history_aliases.iter().chain(&e.heard_as).any(|a| same(a, &item.from)));
        let taught = if noted_only {
            self.note(&item.from, &spelling)
        } else {
            Correction { from: item.from.clone(), to: spelling.clone() }.teach(&mut self.entries)
        };
        if taught {
            item.to = spelling;
            item.added_entry = old.is_none();
            item.previous_term = old.filter(|t| *t != item.to);
            item.state = LearnedState::Learned;
            item.entry_id = self.entries.iter().find(|e| same(&e.term, &item.to)).map(|e| e.id);
        } else if covered {
            item.state = LearnedState::Confirmed;
        }
        taught
    }

    /// Repair repeated edits blocked by an older spelling. Do not invent a new
    /// observation, use dictation history or ask the model again.
    pub(crate) fn recover_repeated_spellings(&mut self, words: &CommonWords) {
        let repeated = |i: &LearnedCorrection| i.state == LearnedState::Waiting && i.count >= 2;
        let candidates: Vec<usize> = self.log.iter().enumerate().filter_map(|(index, item)| {
            if !repeated(item) || item.declined || !item.to.bytes().all(|b| b.is_ascii_alphabetic())
                || !item.from.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ')
                || crate::edit_learning::ordinary(&item.from, words) { return None; }
            let e = self.entries.iter().find(|e| same(&e.term, &item.to))?;
            if !e.enabled || e.term == item.to || e.rejected_aliases.iter().any(|a| same(a, &item.from)) { return None; }
            let conflict = self.log.iter().any(|other| same(&other.to, &item.to)
                && ((other.state == LearnedState::Undone && same(&other.from, &item.from))
                    || (repeated(other) && other.to != item.to)));
            (!conflict).then_some(index)
        }).collect();
        for i in candidates {
            let mut item = self.log[i].clone();
            self.teach(&mut item, false);
            self.log[i] = item;
        }
    }

    /// Remembers the name and what it was heard as, without a rule that would replace the ordinary word.
    fn note(&mut self, from: &str, to: &str) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| same(&e.term, to)) {
            let fresh = entry.enabled && !entry.heard_as.iter().any(|a| same(a, from));
            if fresh {
                entry.heard_as.push(from.into());
            }
            return fresh;
        }
        if self.entries.iter().any(|e| e.aliases.iter().any(|a| same(a, to))) {
            return false;
        }
        let mut entry = LexiconEntry::new(to);
        entry.category = LexiconCategory::Custom;
        entry.heard_as.push(from.into());
        self.entries.insert(0, entry);
        true
    }

    /// Takes a learned word back, and remembers not to learn it again.
    pub fn undo(&mut self, id: Uuid) {
        let Some(item) = self.log.iter_mut().find(|i| i.id == id) else { return };
        if item.state == LearnedState::Learned {
            if let Some(at) = self.entries.iter().position(|e| {
                item.entry_id.is_none_or(|id| id == e.id) && same(&e.term, &item.to)
                    && e.history_aliases.iter().chain(&e.heard_as).any(|a| same(a, &item.from))
            }) {
                reject(&mut self.entries[at], &item.from);
                if let Some(old) = item.previous_term.as_ref().filter(|s| same(s, &item.to) && self.entries[at].term == item.to) {
                    self.entries[at].term.clone_from(old);
                }
                if item.added_entry && item.entry_id.is_some() && self.entries[at].aliases.is_empty() && self.entries[at].heard_as.is_empty() {
                    self.entries.remove(at);
                }
            }
        }
        item.state = LearnedState::Undone;
    }

    /// The owner says a doubtful pair is right.
    pub fn accept(&mut self, doubt: &LexiconDoubt) {
        let (from, to) = (&doubt.from, &doubt.to);
        if doubt.odd_rule {
            if let Some(at) = self.entries.iter().position(|e| same(&e.term, to)) {
                let entry = &mut self.entries[at];
                reject(entry, from);
                // 大球不错 was no word to begin with. A name like TaroBird stays without the bad rule.
                if entry.category == LexiconCategory::Custom && entry.aliases.is_empty() && entry.heard_as.is_empty()
                    && PinyinHelper::is_pure_cjk(to)
                {
                    self.entries.remove(at);
                }
            }
            return;
        }
        let mut item = LearnedCorrection::new(from, to, LearnedState::Waiting);
        if self.teach(&mut item, false) || item.state == LearnedState::Confirmed {
            self.log.retain(|i| !i.is(from, to));
            self.log.insert(0, item);
        }
    }

    /// The owner says there is nothing wrong. Never ask about this pair again.
    pub fn dismiss(&mut self, doubt: &LexiconDoubt) {
        let state = if doubt.odd_rule { LearnedState::Confirmed } else { LearnedState::Undone };
        self.log.retain(|i| !i.is(&doubt.from, &doubt.to));
        self.log.insert(0, LearnedCorrection::new(&doubt.from, &doubt.to, state));
    }
}

fn reject(entry: &mut LexiconEntry, alias: &str) {
    entry.aliases.retain(|a| !same(a, alias));
    entry.history_aliases.retain(|a| !same(a, alias));
    entry.heard_as.retain(|a| !same(a, alias));
    entry.rejected_aliases.push(alias.into());
}

/// Something in the lexicon or the history that only the owner can decide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexiconDoubt {
    pub from: String,
    pub to: String,
    /// True: a learned rule replaces an ordinary word, or half of one.
    /// False: `from` looks like a misheard `to`.
    pub odd_rule: bool,
    pub count: usize,
}

impl LexiconDoubt {
    /// Goes through the lexicon and recent history. Runs on this computer only.
    pub fn find(
        entries: &[LexiconEntry], history: &[HistoryRecord], learned: &[LearnedCorrection], words: &CommonWords,
        fixes_sound_alikes: bool,
    ) -> Vec<Self> {
        let settled = |from: &str, to: &str| learned.iter().any(|i| i.state != LearnedState::Waiting && i.is(from, to));
        let mut out: Vec<Self> = Vec::new();
        for entry in entries.iter().filter(|e| e.enabled) {
            for alias in &entry.history_aliases {
                if !settled(alias, &entry.term) && looks_odd(alias, &entry.term, words) {
                    out.push(Self { from: alias.clone(), to: entry.term.clone(), odd_rule: true, count: 1 });
                }
            }
        }
        for item in learned.iter().filter(|i| i.state == LearnedState::Waiting && !i.declined) {
            out.push(Self { from: item.from.clone(), to: item.to.clone(), odd_rule: false, count: item.count as usize });
        }
        // Unknown words that keep coming back and resemble a term, but not closely enough to be changed unasked.
        let taken: HashSet<String> =
            entries.iter().flat_map(|e| std::iter::once(&e.term).chain(&e.aliases)).map(|s| s.to_lowercase()).collect();
        let mut seen: HashMap<String, (String, &str, usize)> = HashMap::new();
        for record in history {
            for token in TextDiff::tokenize(&record.raw_text).into_iter().collect::<HashSet<_>>() {
                let key = token.to_lowercase();
                if (4..=24).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphabetic())
                    && !words.contains(&token) && !taken.contains(&key)
                {
                    seen.entry(key).or_insert((token, record.raw_text.as_str(), 0)).2 += 1;
                }
            }
        }
        let mut seen: Vec<_> = seen.into_iter().filter(|(_, hit)| hit.2 >= 2).collect();
        seen.sort_by(|a, b| (b.1 .2, &a.0).cmp(&(a.1 .2, &b.0)));
        let terms: Vec<(&LexiconEntry, Vec<u8>)> = entries
            .iter()
            .filter(|e| e.enabled && e.term.len() >= 5 && e.term.bytes().all(|b| b.is_ascii_alphabetic()))
            .map(|e| (e, letters(&e.term)))
            .collect();
        // Judged in its sentence: a lone unknown word passes for a foreign language and is left alone there.
        let fixed = |word: &str, sentence: &str| {
            fixes_sound_alikes
                && edits(sentence, entries, words, &[], &Default::default()).iter().any(|e| e.original.to_lowercase().contains(&word.to_lowercase()))
        };
        for (_, (text, sentence, count)) in seen {
            let heard = letters(&text);
            let near = terms.iter().map(|(e, key)| (e, distance(&heard, key))).min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((entry, _)) = near.filter(|n| n.1 <= 0.42) else { continue };
            if settled(&text, &entry.term)
                || entry.rejected_aliases.iter().any(|a| same(a, &text))
                || fixed(&text, sentence)
                || out.iter().any(|d| !d.odd_rule && same(&d.from, &text) && same(&d.to, &entry.term))
            {
                continue;
            }
            out.push(Self { from: text, to: entry.term.clone(), odd_rule: false, count });
        }
        out
    }
}
