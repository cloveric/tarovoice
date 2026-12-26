use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::diff::TextDiff;
use crate::edit_learning::EditPair;
use crate::formatter::ChineseFormatter;
use crate::i18n::{ui_text, ui_text_fmt};
use crate::learned::{LearnedCorrection, LearnedState, Learning, LexiconDoubt};
use crate::local_install::replace_file_atomically;
use crate::models::{
    AppSettings, AssociationRule, AssociationSource, CandidateStyle, ConflictSeverity,
    EngineLocation, HistoryRecord, ImportPreviewResult, ImportPreviewRow, ImportRowStatus,
    LexiconCategory, LexiconConflict, LexiconConflictKind, LexiconEntry, LexiconExportBundle,
    SceneMode, UiPreferences,
};
use crate::pinyin::PinyinHelper;
use crate::sound_alike::owned;

pub const HISTORY_CAP: usize = 300;
const ENTRIES_FILE: &str = "lexicon.json";
const ASSOCIATIONS_FILE: &str = "associations.json";
const HISTORY_FILE: &str = "history.json";
const SETTINGS_FILE: &str = "settings.json";
const UI_PREFERENCES_FILE: &str = "ui-preferences.json";
const LEARNED_FILE: &str = "learned.json";
const PENDING_DRAFT_FILE: &str = "pending-draft.json";
const MAX_PENDING_DRAFT_BYTES: u64 = 256 * 1024;

/// Uncommitted dictation held in the candidate or focus-mismatch HUD, persisted only for
/// non-private external targets so an unexpected UI crash does not discard the transcript.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingDraft {
    pub text: String,
    pub raw_text: String,
    pub active_app_name: String,
    pub scene: SceneMode,
    pub style: CandidateStyle,
    pub asr_engine_label: String,
    pub engine_location: EngineLocation,
    pub asr_latency_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportApplyResult {
    pub added: usize,
    pub merged: usize,
    pub skipped: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsonImportResult {
    pub entries_added: usize,
    pub associations_added: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreSnapshot {
    Entries {
        label: String,
        entries: Vec<LexiconEntry>,
        learned: Vec<LearnedCorrection>,
        after: Option<(Vec<LexiconEntry>, Vec<LearnedCorrection>)>,
    },
    Associations {
        label: String,
        associations: Vec<AssociationRule>,
        after: Option<Vec<AssociationRule>>,
    },
}

impl StoreSnapshot {
    /// End the manual edit before background learning can change the store.
    pub fn finish(&mut self, store: &LexiconStore) {
        match self {
            Self::Entries { after, .. } if after.is_none() => {
                *after = Some((store.entries.clone(), store.learned.clone()));
            }
            Self::Associations { after, .. } if after.is_none() => {
                *after = Some(store.associations.clone());
            }
            _ => {}
        }
    }
}

// Revert only the rows this edit touched. Later additions and changes survive.
fn undo_rows<T: Clone + PartialEq>(
    current: &mut Vec<T>,
    before: &[T],
    after: &[T],
    id: impl Fn(&T) -> Uuid,
    mut merge_conflict: impl FnMut(&mut T, &T) -> bool,
    reconcile: impl Fn(&mut T, Option<&T>, &T) -> bool,
) {
    let old: HashMap<_, _> = before.iter().map(|e| (id(e), e)).collect();
    let post: HashMap<_, _> = after.iter().map(|e| (id(e), e)).collect();
    current.retain_mut(|live| {
        let Some(&end) = post.get(&id(live)) else { return true };
        let start = old.get(&id(live)).copied();
        if start == Some(end) { return true; }
        if live != end { return reconcile(live, start, end); }
        let Some(start) = start else { return false };
        *live = start.clone();
        true
    });
    for (index, row) in before.iter().enumerate() {
        if !post.contains_key(&id(row)) && !current.iter_mut().any(|e| id(e) == id(row) || merge_conflict(e, row)) {
            current.insert(index.min(current.len()), row.clone());
        }
    }
}

fn undo_entry(live: &mut LexiconEntry, old: Option<&LexiconEntry>, end: &LexiconEntry) -> bool {
    let Some(old) = old else {
        // Dictating the word increases usage, not ownership. Keep only later rules.
        let mut used = end.clone();
        used.frequency = live.frequency;
        used.last_used_at = live.last_used_at;
        if *live == used { return false; }
        live.aliases.retain(|a| !end.aliases.contains(a));
        live.history_aliases.retain(|a| live.aliases.contains(a));
        live.heard_as.retain(|a| !end.heard_as.contains(a));
        return true;
    };
    // Usage counters and aliases can change independently while a manual edit is on the stack.
    macro_rules! restore {
        ($($field:ident),*) => { $(if live.$field == end.$field { live.$field = old.$field.clone(); })* };
    }
    restore!(
        term,
        pinyin,
        initials,
        category,
        pinned,
        enabled,
        note,
        frequency,
        last_used_at
    );
    fn revert(live: &mut Vec<String>, old: &[String], end: &[String]) {
        live.retain(|a| !end.contains(a) || old.contains(a));
        for a in old {
            if !end.contains(a) && !live.contains(a) {
                live.push(a.clone());
            }
        }
    }
    revert(&mut live.aliases, &old.aliases, &end.aliases);
    revert(&mut live.history_aliases, &old.history_aliases, &end.history_aliases);
    revert(&mut live.rejected_aliases, &old.rejected_aliases, &end.rejected_aliases);
    revert(&mut live.heard_as, &old.heard_as, &end.heard_as);
    live.aliases.retain(|a| !live.rejected_aliases.contains(a));
    live.history_aliases.retain(|a| live.aliases.contains(a));
    live.heard_as.retain(|a| !live.rejected_aliases.contains(a));
    true
}

pub struct LexiconStore {
    pub data_directory: PathBuf,
    pub entries: Vec<LexiconEntry>,
    pub associations: Vec<AssociationRule>,
    pub history: Vec<HistoryRecord>,
    /// What automatic learning has seen, newest first.
    pub learned: Vec<LearnedCorrection>,
    pub settings: AppSettings,
    pub ui_preferences: UiPreferences,
    pub last_persistence_error: Option<String>,
    /// Grows with every reported problem, so that a repeated one is noticed too.
    pub persistence_failures: u64,
    pub unreadable_files: HashSet<String>,
}

// Preserve the spelling already in use. Repeated imports must be idempotent.
fn extend_unique(values: &mut Vec<String>, incoming: &[String]) {
    let mut seen: HashSet<_> = values.iter().map(|a| a.to_lowercase()).collect();
    values.extend(
        incoming
            .iter()
            .filter(|a| !a.trim().is_empty() && seen.insert(a.to_lowercase()))
            .cloned(),
    );
}

fn merge_aliases(
    e: &mut LexiconEntry,
    aliases: &[String],
    history: &[String],
    rejected: &[String],
    heard: &[String],
) {
    let accepted: Vec<_> = aliases
        .iter()
        .filter(|a| *a != &e.term && !e.rejected_aliases.iter().any(|r| eq_ignore_case(a, r)))
        .cloned()
        .collect();
    extend_unique(&mut e.aliases, &accepted);
    let rules: Vec<_> = history
        .iter()
        .filter_map(|h| e.aliases.iter().find(|a| eq_ignore_case(a, h)).cloned())
        .collect();
    extend_unique(&mut e.history_aliases, &rules);
    let blocked: Vec<_> = rejected
        .iter()
        .filter(|r| !e.aliases.iter().chain(&e.heard_as).any(|a| eq_ignore_case(r, a)))
        .cloned()
        .collect();
    extend_unique(&mut e.rejected_aliases, &blocked);
    let notes: Vec<_> = heard
        .iter()
        .filter(|a| !e.rejected_aliases.iter().any(|r| eq_ignore_case(a, r)))
        .cloned()
        .collect();
    extend_unique(&mut e.heard_as, &notes);
}

fn merge_word(dest: &mut LexiconEntry, source: &LexiconEntry, metadata: &LexiconEntry) {
    merge_aliases(dest, &source.aliases, &metadata.history_aliases, &metadata.rejected_aliases, &metadata.heard_as);
    dest.pinned |= source.pinned;
    dest.frequency = dest.frequency.max(source.frequency);
    dest.last_used_at = dest.last_used_at.max(source.last_used_at);
    if !source.note.is_empty() && dest.note != source.note {
        if !dest.note.is_empty() { dest.note.push('\n'); }
        dest.note.push_str(&source.note);
    }
}

fn merge_row(e: &mut LexiconEntry, row: &ImportPreviewRow) {
    merge_aliases(
        e,
        &row.aliases,
        &row.history_aliases,
        &row.rejected_aliases,
        &row.heard_as,
    );
}

impl LexiconStore {
    pub fn default_data_directory() -> PathBuf {
        if let Some(env_dir) = std::env::var_os("QINGYU_DATA_DIR") {
            if !env_dir.is_empty() {
                return PathBuf::from(env_dir);
            }
        }
        dirs::config_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("QingYuIME")
    }

    pub fn open(data_directory: Option<PathBuf>, seed_if_empty: bool) -> Self {
        let dir = data_directory.unwrap_or_else(Self::default_data_directory);
        let _ = fs::create_dir_all(&dir);
        let mut store = Self {
            data_directory: dir,
            entries: Vec::new(),
            associations: Vec::new(),
            history: Vec::new(),
            learned: Vec::new(),
            settings: AppSettings::default(),
            ui_preferences: UiPreferences::default(),
            last_persistence_error: None,
            persistence_failures: 0,
            unreadable_files: HashSet::new(),
        };
        store.load_all(seed_if_empty);
        store
    }

    pub fn new_default() -> Self {
        Self::open(None, true)
    }

    pub fn load_all(&mut self, seed_if_empty: bool) {
        if let Some(loaded) = self.read_rows::<LexiconEntry>(ENTRIES_FILE) {
            self.entries = loaded;
        } else if seed_if_empty && !self.unreadable_files.contains(ENTRIES_FILE) {
            self.entries = Self::default_entries();
            self.save_entries();
        }

        if let Some(loaded) = self.read_rows::<AssociationRule>(ASSOCIATIONS_FILE) {
            self.associations = loaded;
        } else if seed_if_empty && !self.unreadable_files.contains(ASSOCIATIONS_FILE) {
            self.associations = Self::default_associations();
            self.save_associations();
        }

        if let Some(loaded) = self.read_rows::<HistoryRecord>(HISTORY_FILE) {
            self.history = loaded;
        } else {
            self.history = Vec::new();
        }
        self.learned = self.read_rows(LEARNED_FILE).unwrap_or_default();

        if let Some(loaded) = self.read_json::<AppSettings>(SETTINGS_FILE) {
            self.settings = loaded;
        } else {
            self.settings = AppSettings::default();
        }

        if let Some(loaded) = self.read_json::<UiPreferences>(UI_PREFERENCES_FILE) {
            self.ui_preferences = loaded;
        } else {
            self.ui_preferences = UiPreferences::default();
        }
    }

    pub fn save_entries(&mut self) -> bool {
        let data = self.entries.clone();
        self.write_json(&data, ENTRIES_FILE)
    }

    pub fn save_associations(&mut self) -> bool {
        let data = self.associations.clone();
        self.write_json(&data, ASSOCIATIONS_FILE)
    }

    pub fn save_history(&mut self) -> bool {
        let data = self.history.clone();
        self.write_json(&data, HISTORY_FILE)
    }

    pub fn save_settings(&mut self) -> bool {
        let data = self.settings.clone();
        self.write_json(&data, SETTINGS_FILE)
    }

    pub fn save_ui_preferences(&mut self) -> bool {
        let data = self.ui_preferences.clone();
        self.write_json(&data, UI_PREFERENCES_FILE)
    }

    pub fn snapshot_entries(&self, label: impl Into<String>) -> StoreSnapshot {
        StoreSnapshot::Entries {
            label: label.into(),
            entries: self.entries.clone(),
            learned: self.learned.clone(),
            after: None,
        }
    }

    pub fn snapshot_associations(&self, label: impl Into<String>) -> StoreSnapshot {
        StoreSnapshot::Associations {
            label: label.into(),
            associations: self.associations.clone(),
            after: None,
        }
    }

    pub fn restore_snapshot(&mut self, snapshot: StoreSnapshot) -> bool {
        match snapshot {
            StoreSnapshot::Entries { entries, learned, after, .. } => {
                let Some((post, log)) = after else { return self.replace_entries(entries) };
                self.change_learning(|l| {
                    let mut rebound = HashMap::new();
                    undo_rows(&mut l.entries, &entries, &post, |e| e.id, |live, old| {
                        if !eq_ignore_case(&live.term, &old.term) { return false; }
                        // Relearned while deleted. Restore the old identity and keep both sets of rules.
                        let mut restored = old.clone();
                        merge_word(&mut restored, live, live);
                        rebound.insert(live.id, old.id);
                        *live = restored;
                        true
                    }, undo_entry);
                    undo_rows(&mut l.log, &learned, &log, |e| e.id, |a, b| a.from == b.from && a.to == b.to, |_, _, _| true);
                    for item in &mut l.log {
                        if let Some(&id) = item.entry_id.and_then(|id| rebound.get(&id)) {
                            item.entry_id = Some(id);
                            item.added_entry = false;
                        }
                    }
                    true
                })
            }
            StoreSnapshot::Associations { associations, after, .. } => {
                let mut next = self.associations.clone();
                undo_rows(&mut next, &associations, after.as_ref().unwrap_or(&self.associations),
                    |a| a.id, |a, b| a.trigger == b.trigger && a.suggestion == b.suggestion, |_, _, _| true);
                if !self.write_json(&next, ASSOCIATIONS_FILE) { return false; }
                self.associations = next;
                true
            }
        }
    }

    pub fn reset_defaults(&mut self) {
        self.entries = Self::default_entries();
        self.associations = Self::default_associations();
        self.save_entries();
        self.save_associations();
    }

    pub fn replace_entries(&mut self, new_entries: Vec<LexiconEntry>) -> bool {
        self.entries = new_entries;
        self.save_entries()
    }

    pub fn replace_associations(&mut self, new_associations: Vec<AssociationRule>) -> bool {
        self.associations = new_associations;
        self.save_associations()
    }

    // MARK: - Conflict & Duplicate Detection

    pub fn detect_conflicts(
        &self,
        candidate: &LexiconEntry,
        ignoring_id: Option<Uuid>,
    ) -> Vec<LexiconConflict> {
        let term = candidate.term.trim();
        if term.is_empty() {
            return Vec::new();
        }
        let ignore = ignoring_id.unwrap_or(candidate.id);
        let mut conflicts = Vec::new();
        // “GitHub, github” is one alias, and an alias that only repeats the term is none.
        let mut seen = HashSet::from([term.to_lowercase()]);
        let aliases: Vec<&String> = candidate.aliases.iter().filter(|a| seen.insert(a.to_lowercase())).collect();

        for other in self.entries.iter().filter(|e| e.id != ignore) {
            if other.term.eq_ignore_ascii_case(term) || other.term.to_lowercase() == term.to_lowercase() {
                conflicts.push(LexiconConflict::new(
                    ConflictSeverity::Error,
                    LexiconConflictKind::DuplicateTerm,
                    ui_text_fmt("与已有词条「{0}」重复（忽略大小写）", &[&other.term]),
                    vec![other.id],
                ));
            }
            if !eq_ignore_case(&other.term, term) && other.aliases.iter().any(|a| eq_ignore_case(a, term)) {
                conflicts.push(LexiconConflict::new(
                    ConflictSeverity::Warning,
                    LexiconConflictKind::AliasMatchesExistingTerm,
                    ui_text_fmt(
                        "词条「{0}」同时是「{1}」的替换别名，可能触发意外改写",
                        &[term, &other.term],
                    ),
                    vec![other.id],
                ));
            }
            for &alias in &aliases {
                if eq_ignore_case(&other.term, alias) {
                    conflicts.push(LexiconConflict::new(
                        ConflictSeverity::Warning,
                        LexiconConflictKind::AliasMatchesExistingTerm,
                        ui_text_fmt(
                            "别名「{0}」与已有词条「{1}」同名，可能覆盖标准词",
                            &[alias, &other.term],
                        ),
                        vec![other.id],
                    ));
                }
                if other.aliases.iter().any(|a| eq_ignore_case(a, alias)) {
                    conflicts.push(LexiconConflict::new(
                        ConflictSeverity::Warning,
                        LexiconConflictKind::DuplicateAlias,
                        ui_text_fmt(
                            "别名「{0}」已被词条「{1}」使用，归属冲突",
                            &[alias, &other.term],
                        ),
                        vec![other.id],
                    ));
                }
            }
            if PinyinHelper::is_pure_cjk(term)
                && PinyinHelper::is_pure_cjk(&other.term)
                && term != other.term
                && candidate.pinyin == other.pinyin
                && !candidate.pinyin.is_empty()
            {
                conflicts.push(LexiconConflict::new(
                    ConflictSeverity::Info,
                    LexiconConflictKind::SamePinyinInfo,
                    ui_text_fmt(
                        "与已有词条「{0}」同音（{1}），将按置顶与词频排序",
                        &[&other.term, &candidate.pinyin],
                    ),
                    vec![other.id],
                ));
            }
        }

        for alias in aliases {
            if let Some(risk) = ChineseFormatter::number_or_negation_risk(alias, term) {
                conflicts.push(LexiconConflict::new(
                    ConflictSeverity::Warning,
                    LexiconConflictKind::RiskyAlias,
                    ui_text_fmt(
                        "别名「{0} → {1}」{2}，系统将默认供确认而非静默替换",
                        &[alias, term, &risk],
                    ),
                    Vec::new(),
                ));
            }
        }
        conflicts
    }

    pub fn all_conflicts(&self) -> Vec<LexiconConflict> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut alias_owners: HashMap<String, Vec<&LexiconEntry>> = HashMap::new();
        let mut term_owners: HashMap<String, Vec<&LexiconEntry>> = HashMap::new();

        for e in &self.entries {
            term_owners
                .entry(e.term.to_lowercase())
                .or_default()
                .push(e);
            let mut seen_for_entry = HashSet::new();
            for a in &e.aliases {
                let key = a.to_lowercase();
                if seen_for_entry.insert(key.clone()) {
                    alias_owners.entry(key).or_default().push(e);
                }
            }
        }

        for list in term_owners.values().filter(|l| l.len() > 1) {
            let names = list
                .iter()
                .map(|e| e.term.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            let msg = ui_text_fmt("存在重复词条：{0}", &[&names]);
            if seen.insert(msg.clone()) {
                out.push(LexiconConflict::new(
                    ConflictSeverity::Error,
                    LexiconConflictKind::DuplicateTerm,
                    msg,
                    list.iter().map(|e| e.id).collect(),
                ));
            }
        }

        for (alias_lower, owners) in &alias_owners {
            if owners.len() > 1 {
                let sample = owners[0]
                    .aliases
                    .iter()
                    .find(|a| a.to_lowercase() == *alias_lower)
                    .map(String::as_str)
                    .unwrap_or(alias_lower.as_str());
                let names = owners
                    .iter()
                    .map(|e| e.term.as_str())
                    .collect::<Vec<_>>()
                    .join(&ui_text("、"));
                let msg = ui_text_fmt("别名「{0}」同时指向：{1}", &[sample, &names]);
                if seen.insert(msg.clone()) {
                    out.push(LexiconConflict::new(
                        ConflictSeverity::Warning,
                        LexiconConflictKind::DuplicateAlias,
                        msg,
                        owners.iter().map(|e| e.id).collect(),
                    ));
                }
            }
            if let Some(term_list) = term_owners.get(alias_lower) {
                for &t in term_list {
                    let other_owners: Vec<&LexiconEntry> =
                        owners.iter().copied().filter(|o| o.id != t.id).collect();
                    if !other_owners.is_empty() {
                        let names = other_owners
                            .iter()
                            .map(|e| e.term.as_str())
                            .collect::<Vec<_>>()
                            .join(&ui_text("、"));
                        let msg = ui_text_fmt("「{0}」既是标准词，又是「{1}」的别名", &[&t.term, &names]);
                        if seen.insert(msg.clone()) {
                            let mut ids = vec![t.id];
                            ids.extend(other_owners.iter().map(|e| e.id));
                            out.push(LexiconConflict::new(
                                ConflictSeverity::Warning,
                                LexiconConflictKind::AliasMatchesExistingTerm,
                                msg,
                                ids,
                            ));
                        }
                    }
                }
            }
        }

        // The maps above have no order of their own.
        out.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.message.cmp(&b.message)));
        out
    }

    pub fn find_conflicts(&self) -> Vec<LexiconConflict> {
        self.all_conflicts()
    }

    pub fn conflict_entry_ids(&self) -> HashSet<Uuid> {
        let mut ids = HashSet::new();
        for c in self.all_conflicts() {
            if c.severity >= ConflictSeverity::Warning {
                ids.extend(c.entry_ids);
            }
        }
        ids
    }

    /// Re-exported convenience wrapper for rule-toggle merge conflict detection.
    pub fn merging_toggle(baseline: &str, draft: &str, result: &str) -> Option<String> {
        TextDiff::merging_toggle(baseline, draft, result)
    }

    // MARK: - Import Preview & Apply

    fn csv_columns(line: &str) -> Option<Vec<String>> {
        let mut fields = Vec::new();
        let mut current = String::new();
        let mut quoted = false;
        let mut closed = false;
        for ch in line.chars() {
            if ch == '"' {
                if quoted {
                    quoted = false;
                    closed = true;
                } else if closed {
                    current.push(ch);
                    quoted = true;
                    closed = false;
                } else if current.is_empty() {
                    quoted = true;
                } else {
                    return None;
                }
            } else if ch == ',' && !quoted {
                fields.push(std::mem::take(&mut current));
                closed = false;
            } else if closed {
                if !ch.is_whitespace() {
                    return None;
                }
            } else {
                current.push(ch);
            }
        }
        if quoted {
            None
        } else {
            fields.push(current);
            Some(fields)
        }
    }

    pub fn preview_import(
        &self,
        text: &str,
        default_category: LexiconCategory,
        file_extension: Option<&str>,
    ) -> ImportPreviewResult {
        let mut rows: Vec<ImportPreviewRow> = Vec::new();
        let mut terms: HashMap<String, HashSet<String>> = HashMap::new();
        let mut owners: HashMap<String, HashSet<String>> = HashMap::new();
        for e in &self.entries {
            let key = e.term.to_lowercase();
            let set = terms.entry(key.clone()).or_default();
            for alias in &e.aliases {
                let a = alias.to_lowercase();
                set.insert(a.clone());
                owners.entry(a).or_default().insert(key.clone());
            }
        }

        let make_invalid = |n: usize, raw: &str, detail: String| {
            ImportPreviewRow::new(n, raw, ImportRowStatus::Invalid, "", default_category, detail)
        };

        let mut imported: HashMap<_, _> = self.entries.iter().map(|e| (e.term.to_lowercase(), e.clone())).collect();
        let mut classify_row = |mut row: ImportPreviewRow| -> ImportPreviewRow {
            row.term = row.term.trim().to_string();
            if row.term.is_empty() || !(0..=1_000_000_000).contains(&row.frequency) {
                return make_invalid(
                    row.line_number,
                    &row.raw_line,
                    ui_text("词条为空或词频超出范围"),
                );
            }
            let key = row.term.to_lowercase();
            let mut seen = HashSet::new();
            row.aliases = row
                .aliases
                .into_iter()
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty() && a != &row.term && seen.insert(a.to_lowercase()))
                .collect();

            let mut reasons: Vec<String> = Vec::new();
            if let Some(other) = owners.get(&key).and_then(|s| s.iter().find(|k| *k != &key)) {
                reasons.push(ui_text_fmt("词条已是「{0}」的别名", &[other]));
            }
            for alias in &row.aliases {
                let a = alias.to_lowercase();
                if a != key && terms.contains_key(&a) {
                    reasons.push(ui_text_fmt("别名「{0}」与标准词相同", &[alias]));
                }
                if let Some(other) = owners.get(&a).and_then(|s| s.iter().find(|k| *k != &key)) {
                    reasons.push(ui_text_fmt("别名「{0}」已归属「{1}」", &[alias, other]));
                }
            }

            if !reasons.is_empty() {
                row.status = ImportRowStatus::Conflict;
                row.detail = reasons.join(&ui_text("；"));
            } else if let Some(known) = terms.get(&key) {
                let additions: Vec<&str> = row
                    .aliases
                    .iter()
                    .filter(|a| !known.contains(&a.to_lowercase()))
                    .map(String::as_str)
                    .collect();
                let current = &imported[&key];
                let mut merged = current.clone();
                merge_row(&mut merged, &row);
                if merged == *current {
                    row.status = ImportRowStatus::Duplicate;
                    row.detail = ui_text("词条已存在，无新增别名");
                } else if additions.is_empty() {
                    row.status = ImportRowStatus::Merge;
                    row.detail = ui_text("合并到已有词条");
                } else {
                    row.status = ImportRowStatus::Merge;
                    let joined = additions.join(&ui_text("、"));
                    row.detail = ui_text_fmt("合并别名「{0}」", &[&joined]);
                }
            } else {
                row.status = ImportRowStatus::Add;
                let cat_title = row.category.title();
                let cnt = row.aliases.len().to_string();
                row.detail = ui_text_fmt("新增词条（{0}）及 {1} 个别名", &[&cat_title, &cnt]);
            }

            if row.status != ImportRowStatus::Conflict {
                merge_row(imported.entry(key.clone()).or_insert_with(|| LexiconEntry::new(&row.term)), &row);
                let entry_set = terms.entry(key.clone()).or_default();
                for a in seen {
                    entry_set.insert(a.clone());
                    owners.entry(a).or_default().insert(key.clone());
                }
            }
            row
        };

        let content = text.strip_prefix('\u{feff}').unwrap_or(text);
        let head = content.trim();
        let ext = file_extension.map(|e| e.to_ascii_lowercase());
        if ext.as_deref() == Some("json") || head.starts_with('{') || head.starts_with('[') {
            let bundle = serde_json::from_str::<LexiconExportBundle>(content).ok();
            let parsed = if let Some(ref b) = bundle {
                if b.version == 1 {
                    Some(b.entries.clone())
                } else {
                    None
                }
            } else {
                serde_json::from_str::<Vec<LexiconEntry>>(content).ok()
            };
            let Some(json_entries) = parsed else {
                return ImportPreviewResult {
                    rows: vec![make_invalid(
                        1,
                        "JSON",
                        ui_text("请使用清语导出的 JSON 词库"),
                    )],
                };
            };
            for (i, e) in json_entries.into_iter().enumerate() {
                let mut row = ImportPreviewRow::new(
                    i + 1,
                    e.term.clone(),
                    ImportRowStatus::Add,
                    e.term,
                    e.category,
                    "",
                );
                row.aliases = e.aliases;
                row.frequency = e.frequency;
                row.pinned = e.pinned;
                row.note = e.note;
                row.enabled = e.enabled;
                row.last_used_at = e.last_used_at;
                row.history_aliases = e.history_aliases;
                row.rejected_aliases = e.rejected_aliases;
                row.heard_as = e.heard_as;
                rows.push(classify_row(row));
            }
            return ImportPreviewResult { rows };
        }

        let head_lower = head.to_lowercase();
        let csv = ext.as_deref() == Some("csv")
            || head_lower.starts_with("term,")
            || head_lower.starts_with("\"term\",");

        let normalized_lines = content.replace("\r\n", "\n").replace('\r', "\n");
        for (idx, line) in normalized_lines.split('\n').enumerate() {
            let n = idx + 1;
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let mut row = ImportPreviewRow::new(
                n,
                line,
                ImportRowStatus::Add,
                trimmed,
                default_category,
                "",
            );
            if csv || line.contains('\t') {
                let fields = if csv {
                    match Self::csv_columns(line) {
                        Some(f) => f,
                        None => {
                            return ImportPreviewResult {
                                rows: vec![make_invalid(
                                    n,
                                    line,
                                    ui_text("CSV 引号不配对或含多行字段"),
                                )],
                            };
                        }
                    }
                } else {
                    line.split('\t').map(str::to_string).collect()
                };
                let cols: Vec<&str> = fields.iter().map(|s| s.trim()).collect();
                if cols
                    .first()
                    .is_some_and(|c| c.eq_ignore_ascii_case("term"))
                    && cols
                        .get(1)
                        .is_some_and(|c| c.eq_ignore_ascii_case("category"))
                {
                    continue;
                }
                if cols.len() > 6 {
                    rows.push(make_invalid(n, line, ui_text("列数超过 6")));
                    continue;
                }
                row.term = cols[0].to_string();
                if let Some(&cat_col) = cols.get(1) {
                    if !cat_col.is_empty() {
                        match LexiconCategory::from_raw(cat_col) {
                            Some(c) => row.category = c,
                            None => {
                                rows.push(make_invalid(n, line, ui_text("分类无法识别")));
                                continue;
                            }
                        }
                    }
                }
                if let Some(&alias_col) = cols.get(2) {
                    row.aliases = alias_col.split([',', '，']).map(str::to_string).collect();
                }
                if let Some(&freq_col) = cols.get(3) {
                    if !freq_col.is_empty() {
                        row.frequency = freq_col.parse::<i64>().unwrap_or(-1);
                    }
                }
                if let Some(&pin_col) = cols.get(4) {
                    let flag = pin_col.to_ascii_lowercase();
                    if !matches!(flag.as_str(), "" | "1" | "0" | "true" | "false") {
                        rows.push(make_invalid(n, line, ui_text("置顶值无效")));
                        continue;
                    }
                    row.pinned = matches!(flag.as_str(), "1" | "true");
                }
                if let Some(&note_col) = cols.get(5) {
                    row.note = note_col.to_string();
                }
            } else if trimmed.contains("->") {
                let parts: Vec<&str> = trimmed.split("->").map(str::trim).collect();
                if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
                    rows.push(make_invalid(n, line, ui_text("请使用「误识别 -> 标准词」格式")));
                    continue;
                }
                row.term = parts[1].to_string();
                row.aliases = vec![parts[0].to_string()];
            }
            rows.push(classify_row(row));
        }

        ImportPreviewResult { rows }
    }

    pub fn apply_import_preview(
        &mut self,
        preview: &ImportPreviewResult,
        skip_conflicts: bool,
        merge_existing: bool,
    ) -> ImportApplyResult {
        let mut next = self.entries.clone();
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut owners: HashMap<String, HashSet<String>> = HashMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            let key = e.term.to_lowercase();
            index.insert(key.clone(), i);
            for alias in &e.aliases {
                owners
                    .entry(alias.to_lowercase())
                    .or_default()
                    .insert(key.clone());
            }
        }
        let mut added = 0usize;
        let mut merged = 0usize;
        for row in &preview.rows {
            if matches!(
                row.status,
                ImportRowStatus::Invalid | ImportRowStatus::Duplicate
            ) || (skip_conflicts && row.status == ImportRowStatus::Conflict)
            {
                continue;
            }
            let key = row.term.to_lowercase();
            if skip_conflicts {
                let term_taken = owners
                    .get(&key)
                    .is_some_and(|s| s.iter().any(|k| k != &key));
                let alias_taken = row.aliases.iter().any(|alias| {
                    let a = alias.to_lowercase();
                    (a != key && index.contains_key(&a))
                        || owners.get(&a).is_some_and(|s| s.iter().any(|k| k != &key))
                });
                if term_taken || alias_taken {
                    continue;
                }
            }
            if let Some(&i) = index.get(&key) {
                if !merge_existing {
                    continue;
                }
                let prior = next[i].clone();
                merge_row(&mut next[i], row);
                if next[i] == prior {
                    continue;
                }
                merged += 1;
            } else {
                index.insert(key.clone(), next.len());
                let mut entry = LexiconEntry::with_options(
                    Uuid::new_v4(),
                    row.term.clone(),
                    row.category,
                    row.aliases.clone(),
                    row.frequency,
                    row.last_used_at,
                    row.pinned,
                    row.enabled,
                    row.note.clone(),
                );
                merge_row(&mut entry, row);
                next.push(entry);
                added += 1;
            }
            for alias in &row.aliases {
                owners
                    .entry(alias.to_lowercase())
                    .or_default()
                    .insert(key.clone());
            }
        }
        if added + merged > 0 {
            if !self.write_json(&next, ENTRIES_FILE) {
                return ImportApplyResult {
                    added: 0,
                    merged: 0,
                    skipped: preview.rows.len(),
                };
            }
            self.entries = next;
        }
        ImportApplyResult {
            added,
            merged,
            skipped: preview.rows.len() - added - merged,
        }
    }

    // MARK: - CRUD & Learning

    pub fn upsert_entry(&mut self, entry: LexiconEntry) {
        let mut normalized = entry.normalized();
        if normalized.term.is_empty() {
            return;
        }
        if let Some(idx) = self.entries.iter().position(|e| e.id == normalized.id) {
            if let Some(target) = self.entries.iter().position(|e| e.id != normalized.id && eq_ignore_case(&e.term, &normalized.term)) {
                let old = self.entries[idx].clone();
                let dest = &mut self.entries[target];
                merge_word(dest, &normalized, &old);
                self.entries.remove(idx);
                self.save_entries();
                return;
            }
            if normalized.term == self.entries[idx].term {
                normalized.history_aliases = self.entries[idx].history_aliases.iter()
                    .filter(|alias| normalized.aliases.contains(alias)).cloned().collect();
                normalized.rejected_aliases = self.entries[idx].rejected_aliases.iter()
                    .filter(|alias| !normalized.aliases.contains(alias)).cloned().collect();
                normalized.heard_as = self.entries[idx].heard_as.clone();
            }
            self.entries[idx] = normalized;
        } else if let Some(idx) = self
            .entries
            .iter()
            .position(|e| eq_ignore_case(&e.term, &normalized.term))
        {
            let existing = &mut self.entries[idx];
            existing.category = normalized.category;
            let mut combined: Vec<String> = existing
                .aliases
                .iter()
                .chain(normalized.aliases.iter())
                .cloned()
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            combined.sort();
            existing.aliases = combined;
            existing.pinned = existing.pinned || normalized.pinned;
            existing.enabled = normalized.enabled;
            if !normalized.note.is_empty() {
                existing.note = normalized.note;
            }
        } else {
            self.entries.insert(0, normalized);
        }
        self.save_entries();
    }

    pub fn delete_entry(&mut self, id: Uuid) {
        self.entries.retain(|e| e.id != id);
        self.save_entries();
    }

    pub fn toggle_entry_enabled(&mut self, id: Uuid) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.enabled = !entry.enabled;
            self.save_entries();
        }
    }

    pub fn toggle_entry_pinned(&mut self, id: Uuid) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.pinned = !entry.pinned;
            self.save_entries();
        }
    }

    pub fn learn_correction(&mut self, wrong: &str, right: &str, category: LexiconCategory) {
        let clean_wrong = wrong.trim();
        let clean_right = right.trim();
        if clean_wrong.is_empty() || clean_right.is_empty() || eq_ignore_case(clean_wrong, clean_right)
        {
            return;
        }
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| eq_ignore_case(&e.term, clean_right))
        {
            if !entry.aliases.iter().any(|a| eq_ignore_case(a, clean_wrong)) {
                entry.aliases.push(clean_wrong.to_string());
            }
            entry.frequency += 2;
            entry.last_used_at = Some(Utc::now());
            entry.enabled = true;
        } else {
            self.entries.insert(
                0,
                LexiconEntry::with_options(
                    Uuid::new_v4(),
                    clean_right,
                    category,
                    vec![clean_wrong.to_string()],
                    3,
                    Some(Utc::now()),
                    false,
                    true,
                    "由纠错自动学习",
                ),
            );
        }
        self.save_entries();
    }

    pub fn record_usage(&mut self, text: &str) {
        let now = Utc::now();
        let lowered = text.to_lowercase();
        let mut changed = false;
        for entry in self.entries.iter_mut().filter(|e| e.enabled) {
            if entry.term.is_empty() {
                continue;
            }
            let matched = if PinyinHelper::contains_cjk(&entry.term) {
                text.contains(&entry.term)
            } else {
                entry.term.chars().count() >= 2 && lowered.contains(&entry.term.to_lowercase())
            };
            if matched {
                entry.frequency += 1;
                entry.last_used_at = Some(now);
                changed = true;
            }
        }
        if changed {
            self.save_entries();
        }
    }

    pub fn upsert_association(&mut self, rule: AssociationRule) {
        if rule.trigger.trim().is_empty() || rule.suggestion.is_empty() {
            return;
        }
        if let Some(idx) = self.associations.iter().position(|r| r.id == rule.id) {
            self.associations[idx] = rule;
        } else if let Some(idx) = self
            .associations
            .iter()
            .position(|r| r.trigger == rule.trigger && r.suggestion == rule.suggestion)
        {
            self.associations[idx].weight = self.associations[idx].weight.max(rule.weight);
            self.associations[idx].enabled = rule.enabled;
        } else {
            self.associations.insert(0, rule);
        }
        self.save_associations();
    }

    pub fn delete_association(&mut self, id: Uuid) {
        self.associations.retain(|r| r.id != id);
        self.save_associations();
    }

    pub fn toggle_association_enabled(&mut self, id: Uuid) {
        if let Some(rule) = self.associations.iter_mut().find(|r| r.id == id) {
            rule.enabled = !rule.enabled;
            self.save_associations();
        }
    }

    pub fn learn_association(&mut self, trigger: &str, suggestion: &str) {
        let clean_trigger = trigger.trim();
        if clean_trigger.is_empty() || suggestion.trim().is_empty() {
            return;
        }
        if let Some(rule) = self
            .associations
            .iter_mut()
            .find(|r| r.trigger == clean_trigger && r.suggestion == suggestion)
        {
            rule.weight += 3;
            rule.enabled = true;
        } else {
            self.associations.insert(
                0,
                AssociationRule::with_options(
                    Uuid::new_v4(),
                    clean_trigger,
                    suggestion,
                    "输入习惯",
                    12,
                    true,
                    AssociationSource::History,
                ),
            );
        }
        self.save_associations();
    }

    pub fn revise_history(&mut self, id: Uuid, text: &str, selected: &[crate::history::Correction]) -> Option<usize> {
        if text.trim().is_empty() { return None; }
        let i = self.history.iter().position(|r| r.id == id)?;
        let original = self.history[i].clone();
        let pairs = crate::history::Correction::review_with_learning(&original, text, &self.entries, &self.learned);
        let repair = crate::edit_learning::repair(self.history[i].display_text(), text, &self.history[i].raw_text, &self.entries);
        let mut changed = self.history.clone();
        changed[i].revised_text = (text != self.history[i].final_text).then(|| text.to_owned());
        if !self.write_json(&changed, HISTORY_FILE) { return None; }
        self.history = changed;
        if let Some(pair) = repair.filter(|_| pairs.iter().any(|p| selected.contains(p))) {
            return Some(self.learn(&[pair], false, false).len());
        }
        let mut next = self.entries.clone();
        let mut n = 0;
        for pair in pairs.iter().filter(|p| selected.contains(p)) {
            let added = pair.teach(&mut next);
            let ids = pair.fragment_ids(&original, text, &next, &self.learned);
            if let Some(ids) = ids { next.retain(|e| !ids.contains(&e.id)); }
            if added || ids.is_some() { n += 1; }
        }
        if n > 0 {
            if !self.write_json(&next, ENTRIES_FILE) { return Some(0); }
            self.entries = next;
        }
        Some(n)
    }

    /// False when the record exists only in memory. `last_persistence_error` may be about another file.
    pub fn append_history(&mut self, record: HistoryRecord) -> bool {
        self.history.insert(0, record);
        if self.history.len() > HISTORY_CAP {
            self.history.truncate(HISTORY_CAP);
        }
        self.save_history()
    }

    pub fn update_history(
        &mut self,
        id: Uuid,
        final_text: &str,
        selected_style: crate::models::CandidateStyle,
    ) {
        if let Some(rec) = self.history.iter_mut().find(|r| r.id == id) {
            rec.final_text = final_text.to_string();
            rec.selected_style = selected_style;
            self.save_history();
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.save_history();
        // Words still waiting for a second correction are leftovers of the same texts.
        self.change_learning(|l| l.log.retain(|i| i.state != LearnedState::Waiting));
    }

    // MARK: - Automatic learning

    fn change_learning<T: Default>(&mut self, change: impl FnOnce(&mut Learning) -> T) -> T {
        let mut next = Learning { entries: self.entries.clone(), log: self.learned.clone() };
        let result = change(&mut next);
        next.log.truncate(200);
        let changed = next.entries != self.entries;
        if changed && !self.write_json(&next.entries, ENTRIES_FILE) {
            return T::default();
        }
        if next.log != self.learned && !self.write_json(&next.log, LEARNED_FILE) {
            let error = self.last_persistence_error.clone();
            if changed && self.save_entries() {
                self.last_persistence_error = error;
            }
            return T::default();
        }
        self.entries = next.entries;
        self.learned = next.log;
        result
    }

    /// Applies what the owner just corrected. Returns only what changed the lexicon.
    /// `with_model`: ordinary words are left to the polish model instead of being replaced everywhere.
    pub fn learn(&mut self, pairs: &[EditPair], hasty: bool, with_model: bool) -> Vec<LearnedCorrection> {
        self.change_learning(|l| l.learn(pairs, hasty, with_model))
    }

    pub fn recover_repeated_spellings(&mut self, words: &crate::CommonWords) {
        if self.settings.learn_from_edits && self.learned.iter().any(|i| i.state == LearnedState::Waiting && i.count >= 2) {
            self.change_learning(|l| l.recover_repeated_spellings(words));
        }
    }

    /// Takes learned words back, and remembers not to learn them again.
    pub fn undo_learned(&mut self, ids: &[Uuid]) {
        self.change_learning(|l| ids.iter().for_each(|id| l.undo(*id)));
    }

    /// The owner answered a doubtful pair.
    pub fn resolve_doubt(&mut self, doubt: &LexiconDoubt, accept: bool) {
        self.change_learning(|l| if accept { l.accept(doubt) } else { l.dismiss(doubt) });
    }

    pub fn save_pending_draft(&self, draft: &PendingDraft) -> bool {
        let path = self.data_directory.join(PENDING_DRAFT_FILE);
        let Ok(bytes) = serde_json::to_vec(draft) else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = append_ext(&path, &format!(".{}.tmp", Uuid::new_v4().simple()));
        if fs::write(&tmp, &bytes)
            .and_then(|()| replace_file_atomically(&tmp, &path))
            .is_err()
        {
            let _ = fs::remove_file(&tmp);
            return false;
        }
        true
    }

    pub fn load_pending_draft(&self) -> Option<PendingDraft> {
        let path = self.data_directory.join(PENDING_DRAFT_FILE);
        let meta = fs::metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > MAX_PENDING_DRAFT_BYTES {
            let _ = fs::remove_file(&path);
            return None;
        }
        let bytes = fs::read(&path).ok()?;
        match serde_json::from_slice::<PendingDraft>(&bytes) {
            Ok(draft) if !draft.text.trim().is_empty() => Some(draft),
            _ => {
                let _ = fs::remove_file(&path);
                None
            }
        }
    }

    pub fn clear_pending_draft(&self) {
        let _ = fs::remove_file(self.data_directory.join(PENDING_DRAFT_FILE));
    }

    pub fn search_entries(
        &self,
        query: &str,
        category: Option<LexiconCategory>,
    ) -> Vec<LexiconEntry> {
        let q = query.trim().to_lowercase();
        let q_compact = q.replace(' ', "");
        let mut out: Vec<LexiconEntry> = self
            .entries
            .iter()
            .filter(|e| {
                if let Some(cat) = category {
                    if e.category != cat {
                        return false;
                    }
                }
                if q.is_empty() {
                    return true;
                }
                e.term.to_lowercase().contains(&q)
                    || e.pinyin.to_lowercase().contains(&q)
                    || e.pinyin.replace(' ', "").contains(&q_compact)
                    || e.initials.to_lowercase().contains(&q_compact)
                    || e.note.to_lowercase().contains(&q)
                    || e.aliases.iter().any(|a| a.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        out.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.frequency.cmp(&a.frequency))
                .then_with(|| a.term.cmp(&b.term))
        });
        out
    }

    /// Names for a recogniser on this computer that takes a word list. Only what the owner added or taught:
    /// every extra word also pulls ordinary speech towards it a little.
    pub fn recognition_words(&self) -> Vec<String> {
        let mut own: Vec<&LexiconEntry> = self
            .entries
            .iter()
            .filter(|e| {
                let longest = if PinyinHelper::contains_cjk(&e.term) { 8 } else { 24 };
                e.enabled && owned(e) && e.category != LexiconCategory::Phrase
                    && (2..=longest).contains(&e.term.chars().count())
                    && e.term.chars().all(|c| c.is_alphanumeric() || " -.+".contains(c))
            })
            .collect();
        own.sort_by_key(|e| std::cmp::Reverse((e.pinned, e.frequency, e.last_used_at)));
        own.into_iter().take(24).map(|e| e.term.clone()).collect()
    }

    pub fn export_json(&self) -> Result<String, serde_json::Error> {
        let bundle = LexiconExportBundle::new(self.entries.clone(), self.associations.clone());
        serde_json::to_string_pretty(&bundle)
    }

    pub fn export_tsv(&self) -> String {
        let mut lines = vec!["term\tcategory\taliases\tfrequency\tpinned\tnote".to_string()];
        for e in &self.entries {
            let alias_str = e.aliases.join(",");
            let clean_note: String = e
                .note
                .split(['\t', '\r', '\n'])
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            lines.push(format!(
                "{}\t{}\t{}\t{}\t{}\t{}",
                e.term,
                e.category.as_str(),
                alias_str,
                e.frequency,
                if e.pinned { "1" } else { "0" },
                clean_note
            ));
        }
        lines.join("\n")
    }

    pub fn import_json(&mut self, content: &str) -> Result<JsonImportResult, String> {
        let bundle: LexiconExportBundle =
            serde_json::from_str(content).map_err(|e| e.to_string())?;
        if bundle.version != 1 {
            return Err("unsupported export bundle version".to_string());
        }
        let preview = self.preview_import(content, LexiconCategory::Custom, Some("json"));
        if preview.invalid_count() > 0 {
            return Err("corrupt lexicon export bundle".to_string());
        }
        let res = self.apply_import_preview(&preview, true, true);
        if res.added + res.merged == 0 && preview.add_count() + preview.merge_count() > 0 {
            return Err("failed to persist imported lexicon".to_string());
        }
        let mut next = self.associations.clone();
        for mut rule in bundle.associations {
            if rule.trigger.is_empty()
                || rule.suggestion.is_empty()
                || next
                    .iter()
                    .any(|r| r.trigger == rule.trigger && r.suggestion == rule.suggestion)
            {
                continue;
            }
            rule.id = Uuid::new_v4();
            next.push(rule);
        }
        let assoc_added = next.len() - self.associations.len();
        if assoc_added > 0 {
            if !self.write_json(&next, ASSOCIATIONS_FILE) {
                return Err("failed to persist imported associations".to_string());
            }
            self.associations = next;
        }
        Ok(JsonImportResult {
            entries_added: res.added,
            associations_added: assoc_added,
        })
    }

    pub fn import_plain_text(&mut self, text: &str, default_category: LexiconCategory) -> usize {
        let preview = self.preview_import(text, default_category, None);
        let res = self.apply_import_preview(&preview, true, true);
        res.added + res.merged
    }

    // MARK: - Persistence Helpers

    /// One bad row must not hide all the others and block every later save.
    /// The untouched original is set aside before the readable rows replace it.
    fn read_rows<T: DeserializeOwned>(&mut self, filename: &str) -> Option<Vec<T>> {
        if let Some(all) = self.read_json(filename) {
            return Some(all);
        }
        let original = fs::read(self.data_directory.join(filename)).ok()?;
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&original).ok()?;
        let total = rows.len();
        let good: Vec<T> = rows
            .into_iter()
            .filter_map(|row| serde_json::from_value(row).ok())
            .collect();
        if good.is_empty() {
            return None;
        }
        let stem = filename.trim_end_matches(".json");
        let backup = (1..)
            .map(|n| format!("{stem}.backup-{n}.json"))
            .find(|name| {
                let path = self.data_directory.join(name);
                !path.exists() || fs::read(&path).is_ok_and(|old| old == original)
            })?;
        fs::write(self.data_directory.join(&backup), &original).ok()?;
        self.unreadable_files.remove(filename);
        let skipped = (total - good.len()).to_string();
        self.persistence_failed(ui_text_fmt(
            "{0} 有 {1} 条无法读取，已跳过。原文件备份为 {2}",
            &[filename, &skipped, &backup],
        ));
        Some(good)
    }

    fn read_json<T: DeserializeOwned>(&mut self, filename: &str) -> Option<T> {
        let path = self.data_directory.join(filename);
        // `replace_file_atomically` may have been cut off between its two renames.
        let previous = append_ext(&path, ".bak");
        if !path.exists() && previous.exists() {
            let _ = fs::rename(&previous, &path);
        }
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.unreadable_files.remove(filename);
                return None;
            }
            Err(_) => {
                self.unreadable_files.insert(filename.to_string());
                self.persistence_failed(ui_text_fmt("无法读取 {0}，已保留原文件", &[filename]));
                return None;
            }
        };
        match serde_json::from_slice::<T>(&bytes) {
            Ok(decoded) => {
                self.unreadable_files.remove(filename);
                Some(decoded)
            }
            Err(_) => {
                self.unreadable_files.insert(filename.to_string());
                self.persistence_failed(ui_text_fmt("无法读取 {0}，已保留原文件", &[filename]));
                None
            }
        }
    }

    fn persistence_failed(&mut self, message: String) {
        self.last_persistence_error = Some(message);
        self.persistence_failures += 1;
    }

    fn write_json<T: Serialize>(&mut self, value: &T, filename: &str) -> bool {
        if self.unreadable_files.contains(filename) {
            self.persistence_failed(ui_text_fmt("{0} 未能读取，已停止覆盖", &[filename]));
            return false;
        }
        let path = self.data_directory.join(filename);
        let bytes = match serde_json::to_vec_pretty(value) {
            Ok(b) => b,
            Err(e) => {
                let err = e.to_string();
                self.persistence_failed(ui_text_fmt("保存 {0} 失败，{1}", &[filename, &err]));
                return false;
            }
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = append_ext(&path, &format!(".{}.tmp", Uuid::new_v4().simple()));
        // Without the flush, a power cut can leave a renamed but empty file.
        let written = fs::File::create(&tmp).and_then(|mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        });
        if let Err(e) = written.and_then(|()| replace_file_atomically(&tmp, &path)) {
            let _ = fs::remove_file(&tmp);
            let err = e.to_string();
            self.persistence_failed(ui_text_fmt("保存 {0} 失败，{1}", &[filename, &err]));
            return false;
        }
        if self.unreadable_files.is_empty() {
            self.last_persistence_error = None;
        }
        true
    }

    // MARK: - Default Seed Data (52 LexiconEntry + 29 AssociationRule)

    pub fn default_entries() -> Vec<LexiconEntry> {
        let entry = |term: &str,
                     category: LexiconCategory,
                     aliases: &[&str],
                     frequency: i64,
                     pinned: bool,
                     note: &str| {
            LexiconEntry::with_options(
                Uuid::new_v4(),
                term,
                category,
                aliases.iter().map(|s| (*s).to_string()).collect(),
                frequency,
                None,
                pinned,
                true,
                note,
            )
        };
        use LexiconCategory::*;
        vec![
            // 技术开发 (18)
            entry(
                "Qwen3-ASR",
                Tech,
                &[
                    "Quin三 A S R",
                    "Quin三 ASR",
                    "Qwen 3 ASR",
                    "千问三ASR",
                    "qwen3 asr",
                    "千问 3 ASR",
                ],
                18,
                true,
                "通义千问语音识别模型",
            ),
            entry("GitHub", Tech, &["Git Hub", "git hub", "github"], 24, true, ""),
            entry("API", Tech, &["A T I", "A P I", "api"], 30, true, ""),
            entry("SwiftUI", Tech, &["Swift UI", "swift ui", "swiftui"], 20, true, ""),
            entry("AppKit", Tech, &["App Kit", "app kit"], 12, false, ""),
            entry("macOS", Tech, &["Mac OS", "MacOS", "macos"], 26, false, ""),
            entry("Apple Silicon", Tech, &["苹果硅", "apple silicon"], 10, false, ""),
            entry("MLX", Tech, &["M L X", "mlx"], 15, false, ""),
            entry("Xcode", Tech, &["X code", "xcode"], 18, false, ""),
            entry("Cursor", Tech, &["cursor"], 16, false, ""),
            entry("TypeScript", Tech, &["Type Script", "typescript"], 16, false, ""),
            entry("Python", Tech, &["python", "派森"], 18, false, ""),
            entry("JSON", Tech, &["json", "J S O N"], 14, false, ""),
            entry("Webhook", Tech, &["Web hook", "webhook"], 9, false, ""),
            entry("WebSocket", Tech, &["Web Socket", "websocket"], 10, false, ""),
            entry("LLM", Tech, &["L L M", "llm"], 15, false, ""),
            entry(
                "InputMethodKit",
                Tech,
                &["Input Method Kit", "IMKit"],
                8,
                false,
                "macOS 系统输入法框架",
            ),
            entry("BYOK", Tech, &["B Y O K"], 8, false, "Bring Your Own Key"),
            // 产品协作与高频易混中文词 (23)
            entry("轻量", General, &[], 16, true, "常与「清亮」混淆"),
            entry("原型", Product, &[], 20, true, "常与「圆形」「原形」混淆"),
            entry("评审", Product, &[], 18, false, "常与「平审」混淆"),
            entry("上下文", Tech, &[], 19, false, ""),
            entry("词库", General, &[], 22, true, ""),
            entry("联想", General, &[], 20, false, ""),
            entry("上屏", General, &[], 18, false, "输入法候选提交到光标"),
            entry("剪贴板", General, &[], 15, false, ""),
            entry("快捷键", General, &[], 17, false, ""),
            entry("延迟", Tech, &[], 16, false, "常与「延长」区分"),
            entry("流式", Tech, &[], 14, false, ""),
            entry("部署", Tech, &[], 15, false, "常与「部属」混淆"),
            entry("排查", Tech, &[], 14, false, ""),
            entry("兼容", Tech, &[], 14, false, ""),
            entry("需求文档", Product, &[], 15, false, ""),
            entry("产品评审会", Product, &[], 16, false, ""),
            entry("上线排期", Product, &[], 14, false, ""),
            entry("交互细节", Product, &[], 13, false, ""),
            entry("优先级", Product, &[], 14, false, ""),
            entry("复用", Tech, &[], 13, false, "常与「附用」混淆"),
            entry("常驻", Tech, &[], 11, false, "常与「长住」混淆"),
            entry("凭据", Tech, &[], 11, false, ""),
            entry("权限", Tech, &[], 14, false, ""),
            // 品牌与人名
            entry(
                "Antigravity",
                PeopleBrand,
                &["anti gravity", "Anti Gravity", "antigravity"],
                18,
                true,
                "",
            ),
            entry(
                "DeepSeek",
                PeopleBrand,
                &["deep seek", "Deep Seek", "deepseek"],
                18,
                true,
                "",
            ),
            entry(
                "ChatGPT",
                PeopleBrand,
                &["chat gpt", "Chat GPT", "chatgpt", "Chat G P T"],
                18,
                true,
                "",
            ),
            entry(
                "OpenAI",
                PeopleBrand,
                &["open ai", "Open AI", "openai"],
                16,
                false,
                "",
            ),
            entry(
                "VS Code",
                Tech,
                &["V S Code", "vscode"],
                14,
                false,
                "",
            ),
            entry(
                "GitLab",
                Tech,
                &["git lab", "Git Lab", "gitlab"],
                12,
                false,
                "",
            ),
            entry(
                "TaroBird",
                PeopleBrand,
                &["taro bird", "Taro Bird", "tarobird"],
                14,
                false,
                "",
            ),
            entry(
                "Typeless",
                PeopleBrand,
                &["type less", "Type Less", "typeless"],
                18,
                true,
                "",
            ),
            entry("清语", PeopleBrand, &[], 14, false, "本项目名称"),
            entry("阿里云百炼", PeopleBrand, &["阿里百炼"], 12, false, ""),
            entry("飞书", PeopleBrand, &["非书"], 16, false, ""),
            entry("微信", PeopleBrand, &[], 20, false, ""),
            entry("Claude", PeopleBrand, &["claude"], 14, false, ""),
            entry("Gemini", PeopleBrand, &["gemini"], 14, false, ""),
            // 常用短语 (4)
            entry("辛苦帮忙看一下，谢谢", Phrase, &[], 12, false, ""),
            entry("我稍后同步最新进展", Phrase, &[], 11, false, ""),
            entry("已收到，我马上处理", Phrase, &[], 12, false, ""),
            entry("随时保持沟通", Phrase, &[], 9, false, ""),
        ]
    }

    pub fn default_associations() -> Vec<AssociationRule> {
        let r = AssociationRule::new;
        vec![
            // 会议与评审 (8)
            r("产品评审会", "请大家提前看下文档。", "会议协作", 20),
            r("产品评审会", "会议链接我稍后发群里。", "会议协作", 18),
            r("产品评审会", "需要额外拉谁一起吗？", "会议协作", 15),
            r("评审", "麻烦提前把问题列在文档里。", "会议协作", 14),
            r("开会", "我提前五分钟进会议室。", "会议协作", 14),
            r("三点半", "大概一个小时。", "会议协作", 12),
            r("明天", "上午方便同步一下吗？", "日程安排", 13),
            r("明天", "下午我把更新版发给你。", "日程安排", 12),
            // 日常沟通 (9)
            r("收到", "我马上看一下。", "日常回复", 20),
            r("收到", "感谢同步！", "日常回复", 17),
            r("好的", "没问题，我来跟进。", "日常回复", 16),
            r("好的", "稍后有结果告诉你。", "日常回复", 14),
            r("麻烦", "帮忙确认一下，谢谢。", "礼貌结尾", 18),
            r("辛苦", "帮忙看一下，有问题随时叫我。", "礼貌结尾", 17),
            r("不好意思", "让你久等了。", "日常回复", 18),
            r("晚点", "我整理好发你。", "日常回复", 15),
            r("谢谢", "有需要随时沟通。", "礼貌结尾", 12),
            // 开发与项目 (12)
            r("原型", "你先体验下交互细节，看看哪里要调。", "产品开发", 16),
            r("跑通", "接下来我把边界情况再补一轮测试。", "产品开发", 16),
            r("延迟", "短句基本在半秒左右。", "产品开发", 13),
            r("词库", "支持自定义热词和同音纠错。", "产品开发", 14),
            r("问题", "我先本地复现一下原因。", "产品开发", 15),
            r("已更新", "麻烦拉最新代码再试一下。", "产品开发", 16),
            r("隐私", "默认全部在本地处理。", "产品开发", 14),
            r("方案", "你看下这个方向是否合适？", "产品开发", 15),
            r("专业名词", "后续也可以随时加入个人词库。", "产品开发", 14),
            r("润色", "需要的话也能一键切回原文。", "产品开发", 13),
            r("测试", "全部通过后我发你验收。", "产品开发", 14),
            r("文档", "链接贴在下面了。", "产品开发", 13),
        ]
    }
}

fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

fn append_ext(path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}
