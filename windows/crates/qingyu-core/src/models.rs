use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Mutex;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use thiserror::Error;
use url::{Host, Url};
use uuid::Uuid;

use crate::diff::{DiffSegment, TextDiff};
use crate::focus_guard::FocusTarget;
use crate::i18n::{ui_text, ui_text_fmt, InterfaceLanguage};
use crate::pinyin::PinyinHelper;
use crate::terminal_processes::default_terminal_processes;
use crate::dictation_action::{DictationAction, DictationShortcut, TranslationLanguage};

/// ISO-8601 UTC serde matching Swift's `JSONEncoder.DateEncodingStrategy.iso8601`
/// (whole seconds with `Z` suffix on serialize; accepts fractional seconds on deserialize).
pub mod iso8601_utc {
    use super::*;

    pub fn serialize<S: Serializer>(dt: &DateTime<Utc>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&dt.to_rfc3339_opts(SecondsFormat::Secs, true))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<DateTime<Utc>, D::Error> {
        let s = String::deserialize(deserializer)?;
        DateTime::parse_from_rfc3339(&s)
            .map(|dt| dt.with_timezone(&Utc))
            .map_err(serde::de::Error::custom)
    }
}

pub mod iso8601_utc_opt {
    use super::*;

    pub fn serialize<S: Serializer>(
        dt: &Option<DateTime<Utc>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match dt {
            Some(v) => serializer.serialize_some(&v.to_rfc3339_opts(SecondsFormat::Secs, true)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<DateTime<Utc>>, D::Error> {
        let opt = Option::<String>::deserialize(deserializer)?;
        match opt {
            Some(s) => DateTime::parse_from_rfc3339(&s)
                .map(|dt| Some(dt.with_timezone(&Utc)))
                .map_err(serde::de::Error::custom),
            None => Ok(None),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SceneMode {
    #[default]
    Auto,
    General,
    Chat,
    Coding,
    Email,
    Notes,
}

impl SceneMode {
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::General,
        Self::Chat,
        Self::Coding,
        Self::Email,
        Self::Notes,
    ];
    pub const CONCRETE: [Self; 5] = [
        Self::General,
        Self::Chat,
        Self::Coding,
        Self::Email,
        Self::Notes,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::General => "general",
            Self::Chat => "chat",
            Self::Coding => "coding",
            Self::Email => "email",
            Self::Notes => "notes",
        }
    }

    pub fn prompt_title(self) -> &'static str {
        match self {
            Self::Auto => "自动场景",
            Self::General => "通用",
            Self::Chat => "聊天",
            Self::Coding => "代码",
            Self::Email => "邮件",
            Self::Notes => "笔记",
        }
    }

    pub fn title(self) -> String {
        ui_text(self.prompt_title())
    }

    pub fn short_title(self) -> String {
        if self == Self::Auto {
            ui_text("自动")
        } else {
            self.title()
        }
    }

    pub fn prompt_subtitle(self) -> &'static str {
        match self {
            Self::Auto => "根据当前前台应用自动切换语气与标点",
            Self::General => "保留原意和原语种，整理为自然流畅的书面语",
            Self::Chat => "更轻快口语化，单句默认省略末尾句号",
            Self::Coding => "严格保留英文技术术语、标识符与代码格式",
            Self::Email => "礼貌得体，适合对外沟通与汇报",
            Self::Notes => "结构清晰，自动识别分点与待办",
        }
    }

    pub fn subtitle(self) -> String {
        ui_text(self.prompt_subtitle())
    }

    pub fn default_style(self) -> CandidateStyle {
        match self {
            Self::Auto | Self::General => CandidateStyle::Polished,
            Self::Chat => CandidateStyle::Concise,
            Self::Coding => CandidateStyle::Corrected,
            Self::Email => CandidateStyle::Formal,
            Self::Notes => CandidateStyle::Bulleted,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineLocation {
    #[default]
    Local,
    Cloud,
    Simulated,
}

impl EngineLocation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Cloud => "cloud",
            Self::Simulated => "simulated",
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Local => ui_text("本机"),
            Self::Cloud => ui_text("云端"),
            Self::Simulated => ui_text("模拟"),
        }
    }

    pub fn detail_label(self) -> String {
        match self {
            Self::Local => ui_text("本机 · 离线"),
            Self::Cloud => ui_text("云端 · 联网"),
            Self::Simulated => ui_text("本地模拟"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommitStyle {
    #[default]
    DirectWithUndo,
    CandidateBar,
}

impl CommitStyle {
    pub const ALL: [Self; 2] = [Self::DirectWithUndo, Self::CandidateBar];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectWithUndo => "directWithUndo",
            Self::CandidateBar => "candidateBar",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::DirectWithUndo => ui_text("直接上屏（推荐）"),
            Self::CandidateBar => ui_text("浮窗先确认"),
        }
    }

    pub fn summary(self) -> String {
        match self {
            Self::DirectWithUndo => ui_text("说完自动插入当前输入框，保留撤销与切回原文浮条（切窗时自动暂停）"),
            Self::CandidateBar => ui_text("先显示简洁可编辑浮窗，确认或编辑后按 ⌘↵ 上屏"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LexiconCategory {
    #[default]
    General,
    Tech,
    Product,
    PeopleBrand,
    Phrase,
    Custom,
}

impl<'de> Deserialize<'de> for LexiconCategory {
    /// A category added by a newer version must not make the entry unreadable.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_raw(&String::deserialize(deserializer)?).unwrap_or(Self::Custom))
    }
}

impl LexiconCategory {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Tech,
        Self::Product,
        Self::PeopleBrand,
        Self::Phrase,
        Self::Custom,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Tech => "tech",
            Self::Product => "product",
            Self::PeopleBrand => "peopleBrand",
            Self::Phrase => "phrase",
            Self::Custom => "custom",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        match raw {
            "general" => Some(Self::General),
            "tech" => Some(Self::Tech),
            "product" => Some(Self::Product),
            "peopleBrand" => Some(Self::PeopleBrand),
            "phrase" => Some(Self::Phrase),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::General => ui_text("通用高频"),
            Self::Tech => ui_text("技术开发"),
            Self::Product => ui_text("产品协作"),
            Self::PeopleBrand => ui_text("人名品牌"),
            Self::Phrase => ui_text("常用短语"),
            Self::Custom => ui_text("自定义"),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_one() -> i64 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LexiconEntry {
    pub id: Uuid,
    pub term: String,
    #[serde(default)]
    pub pinyin: String,
    #[serde(default)]
    pub initials: String,
    #[serde(default)]
    pub category: LexiconCategory,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history_aliases: Vec<String>,
    /// Words the owner changed back. Never corrected to this term again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejected_aliases: Vec<String>,
    /// Ordinary words the owner has changed into this term. Only the polish model may do the same, where it fits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heard_as: Vec<String>,
    #[serde(default = "default_one")]
    pub frequency: i64,
    #[serde(default, with = "iso8601_utc_opt", skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub note: String,
}

impl LexiconEntry {
    pub fn new(term: impl Into<String>) -> Self {
        Self::with_options(
            Uuid::new_v4(),
            term,
            LexiconCategory::General,
            Vec::new(),
            1,
            None,
            false,
            true,
            "",
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_options(
        id: Uuid,
        term: impl Into<String>,
        category: LexiconCategory,
        aliases: Vec<String>,
        frequency: i64,
        last_used_at: Option<DateTime<Utc>>,
        pinned: bool,
        enabled: bool,
        note: impl Into<String>,
    ) -> Self {
        let trimmed = term.into().trim().to_string();
        let computed = PinyinHelper::analyze(&trimmed);
        let mut seen = HashSet::new();
        let dedup_aliases: Vec<String> = aliases
            .into_iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty() && a != &trimmed && seen.insert(a.to_lowercase()))
            .collect();
        Self {
            id,
            term: trimmed,
            pinyin: computed.joined,
            initials: computed.initials,
            category,
            aliases: dedup_aliases,
            history_aliases: Vec::new(),
            rejected_aliases: Vec::new(),
            heard_as: Vec::new(),
            frequency: frequency.max(0),
            last_used_at,
            pinned,
            enabled,
            note: note.into(),
        }
    }

    pub fn normalized(&self) -> Self {
        Self::with_options(
            self.id,
            self.term.clone(),
            self.category,
            self.aliases.clone(),
            self.frequency,
            self.last_used_at,
            self.pinned,
            self.enabled,
            self.note.clone(),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictSeverity {
    Info,
    Warning,
    Error,
}

impl ConflictSeverity {
    pub fn label(self) -> String {
        match self {
            Self::Info => ui_text("提示"),
            Self::Warning => ui_text("冲突"),
            Self::Error => ui_text("重复"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LexiconConflictKind {
    DuplicateTerm,
    AliasMatchesExistingTerm,
    DuplicateAlias,
    RiskyAlias,
    SamePinyinInfo,
}

impl LexiconConflictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DuplicateTerm => "duplicateTerm",
            Self::AliasMatchesExistingTerm => "aliasMatchesExistingTerm",
            Self::DuplicateAlias => "duplicateAlias",
            Self::RiskyAlias => "riskyAlias",
            Self::SamePinyinInfo => "samePinyinInfo",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LexiconConflict {
    pub id: String,
    pub severity: ConflictSeverity,
    pub kind: LexiconConflictKind,
    pub message: String,
    #[serde(rename = "entryIDs")]
    pub entry_ids: Vec<Uuid>,
}

impl LexiconConflict {
    pub fn new(
        severity: ConflictSeverity,
        kind: LexiconConflictKind,
        message: impl Into<String>,
        entry_ids: Vec<Uuid>,
    ) -> Self {
        let message = message.into();
        Self {
            id: format!("{}-{message}", kind.as_str()),
            severity,
            kind,
            message,
            entry_ids,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportRowStatus {
    Add,
    Merge,
    Duplicate,
    Conflict,
    Invalid,
}

impl ImportRowStatus {
    pub fn label(self) -> String {
        match self {
            Self::Add => ui_text("新增"),
            Self::Merge => ui_text("合并别名"),
            Self::Duplicate => ui_text("重复跳过"),
            Self::Conflict => ui_text("存在冲突"),
            Self::Invalid => ui_text("格式无效"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPreviewRow {
    pub line_number: usize,
    pub raw_line: String,
    pub history_aliases: Vec<String>,
    pub rejected_aliases: Vec<String>,
    pub heard_as: Vec<String>,
    pub enabled: bool,
    pub last_used_at: Option<DateTime<Utc>>,
    pub status: ImportRowStatus,
    pub term: String,
    pub category: LexiconCategory,
    pub aliases: Vec<String>,
    pub frequency: i64,
    pub pinned: bool,
    pub note: String,
    pub detail: String,
}

impl ImportPreviewRow {
    pub fn new(
        line_number: usize,
        raw_line: impl Into<String>,
        status: ImportRowStatus,
        term: impl Into<String>,
        category: LexiconCategory,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            line_number,
            raw_line: raw_line.into(),
            history_aliases: Vec::new(),
            rejected_aliases: Vec::new(),
            heard_as: Vec::new(),
            enabled: true,
            last_used_at: None,
            status,
            term: term.into(),
            category,
            aliases: Vec::new(),
            frequency: 1,
            pinned: false,
            note: String::new(),
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportPreviewResult {
    pub rows: Vec<ImportPreviewRow>,
}

impl ImportPreviewResult {
    pub fn add_count(&self) -> usize {
        self.rows.iter().filter(|r| r.status == ImportRowStatus::Add).count()
    }
    pub fn merge_count(&self) -> usize {
        self.rows.iter().filter(|r| r.status == ImportRowStatus::Merge).count()
    }
    pub fn duplicate_count(&self) -> usize {
        self.rows.iter().filter(|r| r.status == ImportRowStatus::Duplicate).count()
    }
    pub fn conflict_count(&self) -> usize {
        self.rows.iter().filter(|r| r.status == ImportRowStatus::Conflict).count()
    }
    pub fn invalid_count(&self) -> usize {
        self.rows.iter().filter(|r| r.status == ImportRowStatus::Invalid).count()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssociationSource {
    #[default]
    Builtin,
    Custom,
    Lexicon,
    History,
}

impl AssociationSource {
    pub fn label(self) -> String {
        match self {
            Self::Builtin => ui_text("内置"),
            Self::Custom => ui_text("自定义"),
            Self::Lexicon => ui_text("词库"),
            Self::History => ui_text("习惯"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssociationRule {
    pub id: Uuid,
    pub trigger: String,
    pub suggestion: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub weight: i64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub source: AssociationSource,
}

impl AssociationRule {
    pub fn new(
        trigger: impl Into<String>,
        suggestion: impl Into<String>,
        category: impl Into<String>,
        weight: i64,
    ) -> Self {
        Self::with_options(
            Uuid::new_v4(),
            trigger,
            suggestion,
            category,
            weight,
            true,
            AssociationSource::Builtin,
        )
    }

    pub fn with_options(
        id: Uuid,
        trigger: impl Into<String>,
        suggestion: impl Into<String>,
        category: impl Into<String>,
        weight: i64,
        enabled: bool,
        source: AssociationSource,
    ) -> Self {
        Self {
            id,
            trigger: trigger.into().trim().to_string(),
            suggestion: suggestion.into(),
            category: category.into(),
            weight,
            enabled,
            source,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssociationItem {
    pub id: String,
    pub display_text: String,
    pub insert_text: String,
    /// Number of trailing Unicode scalar characters to replace before inserting.
    pub replace_trailing_length: usize,
    pub trigger: String,
    pub source: AssociationSource,
    pub score: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditRisk {
    Low,
    Medium,
    High,
}

impl EditRisk {
    pub fn label(self) -> String {
        match self {
            Self::Low => ui_text("低风险"),
            Self::Medium => ui_text("轻度润色"),
            Self::High => ui_text("高风险·需确认"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditKind {
    AliasCorrection,
    FillerRemoval,
    SelfCorrection,
    Enumeration,
    PunctuationAndSpacing,
    Homophone,
    TonePolish,
    LlmRewrite,
    TermRestoration,
    SpokenNumber,
}

impl EditKind {
    pub fn label(self) -> String {
        match self {
            Self::AliasCorrection => ui_text("词库替换"),
            Self::FillerRemoval => ui_text("去口水词"),
            Self::SelfCorrection => ui_text("改口精简"),
            Self::Enumeration => ui_text("自动分点"),
            Self::PunctuationAndSpacing => ui_text("标点空格"),
            Self::Homophone => ui_text("同音建议"),
            Self::TonePolish => ui_text("语气调整"),
            Self::LlmRewrite => ui_text("AI 润色"),
            Self::TermRestoration => ui_text("恢复词库拼写"),
            Self::SpokenNumber => ui_text("数字格式"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextEditItem {
    pub id: String,
    pub kind: EditKind,
    pub risk: EditRisk,
    pub original: String,
    pub replacement: String,
    pub reason: String,
    pub applied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protection_note: Option<String>,
    #[serde(default)]
    pub learnable_pair: bool,
    /// UTF-8 byte ranges in the original transcript (not persisted to stay compatible with macOS).
    #[serde(skip)]
    pub(crate) alias_ranges: Option<Vec<(usize, usize)>>,
    #[serde(skip)]
    pub(crate) occurrence_from_end: Option<usize>,
}

/// Alias for callers referring to edit suggestions.
pub type EditSuggestion = TextEditItem;

impl TextEditItem {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        kind: EditKind,
        risk: EditRisk,
        original: impl Into<String>,
        replacement: impl Into<String>,
        reason: impl Into<String>,
        applied: bool,
        protection_note: Option<String>,
        learnable_pair: bool,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            risk,
            original: original.into(),
            replacement: replacement.into(),
            reason: reason.into(),
            applied,
            protection_note,
            learnable_pair,
            alias_ranges: None,
            occurrence_from_end: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CorrectionReason {
    Alias,
    PinyinHomophone,
    FuzzyPinyin,
}

impl CorrectionReason {
    pub fn label(self) -> String {
        match self {
            Self::Alias => ui_text("词库别名"),
            Self::PinyinHomophone => ui_text("同音建议"),
            Self::FuzzyPinyin => ui_text("近音建议"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrectionHint {
    pub id: String,
    pub original: String,
    pub replacement: String,
    pub reason: CorrectionReason,
    pub confidence: f64,
    #[serde(rename = "entryID", default, skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<Uuid>,
}

impl CorrectionHint {
    pub fn new(
        original: impl Into<String>,
        replacement: impl Into<String>,
        reason: CorrectionReason,
        confidence: f64,
        entry_id: Option<Uuid>,
    ) -> Self {
        let original = original.into();
        let replacement = replacement.into();
        Self {
            id: format!("{original}->{replacement}"),
            original,
            replacement,
            reason,
            confidence,
            entry_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedReplacement {
    pub original: String,
    pub replacement: String,
}

impl AppliedReplacement {
    pub fn new(original: impl Into<String>, replacement: impl Into<String>) -> Self {
        Self {
            original: original.into(),
            replacement: replacement.into(),
        }
    }

    pub fn id(&self) -> String {
        format!("{}->{}", self.original, self.replacement)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CandidateStyle {
    AiPolished,
    #[default]
    Polished,
    Corrected,
    Concise,
    Formal,
    Bulleted,
    SelfCorrected,
    Raw,
}

impl CandidateStyle {
    pub const ALL: [Self; 8] = [
        Self::AiPolished,
        Self::Polished,
        Self::Corrected,
        Self::Concise,
        Self::Formal,
        Self::Bulleted,
        Self::SelfCorrected,
        Self::Raw,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AiPolished => "aiPolished",
            Self::Polished => "polished",
            Self::Corrected => "corrected",
            Self::Concise => "concise",
            Self::Formal => "formal",
            Self::Bulleted => "bulleted",
            Self::SelfCorrected => "selfCorrected",
            Self::Raw => "raw",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::AiPolished => ui_text("AI 润色"),
            Self::Polished => ui_text("安全整理"),
            Self::Corrected => ui_text("仅纠错"),
            Self::Concise => ui_text("精简口语"),
            Self::Formal => ui_text("书面正式"),
            Self::Bulleted => ui_text("分点排版"),
            Self::SelfCorrected => ui_text("改口精简"),
            Self::Raw => ui_text("原始听写"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateItem {
    pub id: String,
    pub rank: usize,
    pub style: CandidateStyle,
    pub text: String,
    pub is_recommended: bool,
    pub is_high_risk: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl CandidateItem {
    pub fn new(
        rank: usize,
        style: CandidateStyle,
        text: impl Into<String>,
        is_recommended: bool,
        is_high_risk: bool,
        note: Option<String>,
    ) -> Self {
        Self {
            id: format!("{}-{rank}", style.as_str()),
            rank,
            style,
            text: text.into(),
            is_recommended,
            is_high_risk,
            note,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateSession {
    #[serde(skip)]
    pub spelling_context: crate::SpellingContext,
    pub id: Uuid,
    pub raw_text: String,
    pub edited_text: String,
    pub primary_style: CandidateStyle,
    pub has_manual_edits: bool,
    pub audio_duration_ms: i64,
    pub asr_latency_ms: i64,
    pub polish_latency_ms: i64,
    pub scene: SceneMode,
    pub active_app_name: String,
    #[serde(rename = "activeBundleID")]
    pub active_bundle_id: String,
    pub target: Option<FocusTarget>,
    pub is_private_app: bool,
    pub candidates: Vec<CandidateItem>,
    pub edits: Vec<TextEditItem>,
    pub diff_segments: Vec<DiffSegment>,
    pub applied_replacements: Vec<AppliedReplacement>,
    pub corrections: Vec<CorrectionHint>,
    pub associations: Vec<AssociationItem>,
    pub selected_index: usize,
    pub asr_engine_label: String,
    pub engine_location: EngineLocation,
    pub rewrite_engine_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_latency_ms: Option<i64>,
    #[serde(default)]
    pub is_polishing: bool,
    #[serde(default)]
    pub polish_rejected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_llm_polish: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_status_note: Option<String>,
    /// Set when a feature shortcut asked for a translation or a style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<DictationAction>,
    #[serde(with = "iso8601_utc")]
    pub created_at: DateTime<Utc>,
}

impl CandidateSession {
    pub fn context_for(&self, settings: &AppSettings) -> crate::SpellingContext {
        if settings.use_window_context && settings.fix_sound_alikes && !self.is_private_app
            && !settings.is_private_app(&self.active_bundle_id) {
            self.spelling_context.clone()
        } else { Default::default() }
    }

    pub fn applied_edits(&self) -> Vec<&TextEditItem> {
        self.edits.iter().filter(|e| e.applied).collect()
    }

    pub fn suggested_edits(&self) -> Vec<&TextEditItem> {
        self.edits.iter().filter(|e| !e.applied).collect()
    }

    pub fn has_changes_from_raw(&self) -> bool {
        self.edited_text != self.raw_text
    }

    pub fn alternative_candidates(&self) -> Vec<&CandidateItem> {
        let current_trimmed = self.edited_text.trim();
        let current_len = current_trimmed.chars().count();
        let raw_trimmed = self.raw_text.trim();
        self.candidates
            .iter()
            .filter(|item| {
                let t = item.text.trim();
                if t == current_trimmed {
                    return false;
                }
                if item.style == CandidateStyle::Raw {
                    return current_trimmed != raw_trimmed;
                }
                if item.style == CandidateStyle::AiPolished
                    || (self.primary_style == CandidateStyle::AiPolished
                        && item.style == CandidateStyle::Polished)
                {
                    return true;
                }
                if t.chars().count() > 20
                    && current_len > 20
                    && TextDiff::normalized_similarity(t, current_trimmed) >= 0.94
                {
                    return false;
                }
                true
            })
            .collect()
    }

    pub fn selected_candidate(&self) -> Option<&CandidateItem> {
        self.candidates
            .get(self.selected_index)
            .or_else(|| self.candidates.first())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub id: Uuid,
    #[serde(with = "iso8601_utc")]
    pub timestamp: DateTime<Utc>,
    pub active_app_name: String,
    pub scene: SceneMode,
    pub raw_text: String,
    pub final_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revised_text: Option<String>,
    pub selected_style: CandidateStyle,
    pub asr_engine_label: String,
    pub engine_location: EngineLocation,
    pub asr_latency_ms: i64,
    pub applied_replacements: Vec<AppliedReplacement>,
    pub applied_edits: Vec<TextEditItem>,
}

impl HistoryRecord {
    pub fn display_text(&self) -> &str { self.revised_text.as_deref().unwrap_or(&self.final_text) }
}

impl<'de> Deserialize<'de> for HistoryRecord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(deserializer)?;
        let obj = v
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("expected HistoryRecord object"))?;
        let req = |k: &str| {
            obj.get(k)
                .ok_or_else(|| serde::de::Error::missing_field("history field"))
        };
        let id: Uuid = serde_json::from_value(req("id")?.clone()).map_err(serde::de::Error::custom)?;
        let ts_str: String =
            serde_json::from_value(req("timestamp")?.clone()).map_err(serde::de::Error::custom)?;
        let timestamp = DateTime::parse_from_rfc3339(&ts_str)
            .map(|dt| dt.with_timezone(&Utc))
            .map_err(serde::de::Error::custom)?;
        let active_app_name: String = serde_json::from_value(req("activeAppName")?.clone())
            .map_err(serde::de::Error::custom)?;
        let scene = decode_field(obj, "scene").unwrap_or(SceneMode::General);
        let raw_text: String =
            serde_json::from_value(req("rawText")?.clone()).map_err(serde::de::Error::custom)?;
        let final_text: String =
            serde_json::from_value(req("finalText")?.clone()).map_err(serde::de::Error::custom)?;
        let selected_style = obj
            .get("selectedStyle")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or(CandidateStyle::Polished);
        let asr_engine_label: String = serde_json::from_value(req("asrEngineLabel")?.clone())
            .map_err(serde::de::Error::custom)?;
        let engine_location = obj
            .get("engineLocation")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or(EngineLocation::Local);
        let asr_latency_ms: i64 = serde_json::from_value(req("asrLatencyMs")?.clone())
            .map_err(serde::de::Error::custom)?;
        let applied_replacements = obj
            .get("appliedReplacements")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let applied_edits = obj
            .get("appliedEdits")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();

        Ok(Self {
            id,
            timestamp,
            active_app_name,
            scene,
            raw_text,
            final_text,
            revised_text: v.get("revisedText").and_then(|x| x.as_str()).map(str::to_owned),
            selected_style,
            asr_engine_label,
            engine_location,
            asr_latency_ms,
            applied_replacements,
            applied_edits,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CredentialStorageMode {
    #[default]
    Keychain,
    SessionOnly,
    Environment,
}

/// Alias matching the secret storage resolution mode (`keychain` / `sessionOnly` / `environment`).
pub type SecretResolution = CredentialStorageMode;

impl CredentialStorageMode {
    pub const ALL: [Self; 3] = [Self::Keychain, Self::SessionOnly, Self::Environment];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Keychain => "keychain",
            Self::SessionOnly => "sessionOnly",
            Self::Environment => "environment",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::Keychain => ui_text("钥匙串保存"),
            Self::SessionOnly => ui_text("仅本次生效"),
            Self::Environment => ui_text("环境变量"),
        }
    }

    pub fn subtitle(self) -> String {
        match self {
            Self::Keychain => ui_text("存入本机 macOS 钥匙串（推荐，重启后免重填，不写入配置文件）"),
            Self::SessionOnly => ui_text("仅保留在内存中，退出清语后自动清除"),
            Self::Environment => ui_text("从启动进程的环境变量读取（适合开发者）"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretSlot {
    Primary,
    Secondary,
}

impl SecretSlot {
    pub const ALL: [Self; 2] = [Self::Primary, Self::Secondary];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
        }
    }

    pub fn is_secondary(self) -> bool {
        matches!(self, Self::Secondary)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VolcengineAuthMode {
    #[default]
    ApiKey,
    AppKeyPair,
}

impl VolcengineAuthMode {
    pub const ALL: [Self; 2] = [Self::ApiKey, Self::AppKeyPair];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApiKey => "apiKey",
            Self::AppKeyPair => "appKeyPair",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::ApiKey => ui_text("新版单 API Key"),
            Self::AppKeyPair => "App ID + Access Token".to_string(),
        }
    }
}

/// Non-secret configuration for a single cloud ASR provider.
/// Raw API keys are never stored in this struct or in `settings.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudASRConfig {
    pub endpoint: String,
    pub model: String,
    #[serde(rename = "resourceID")]
    pub resource_id: String,
    pub volc_auth_mode: VolcengineAuthMode,
    pub language: String,
    #[serde(rename = "enableITN")]
    pub enable_itn: bool,
    #[serde(rename = "enableDDC", default)]
    pub enable_ddc: bool,
    pub credential_mode: CredentialStorageMode,
    pub api_key_env_var: String,
    pub secondary_key_env_var: String,
}

impl Default for CloudASRConfig {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            model: String::new(),
            resource_id: String::new(),
            volc_auth_mode: VolcengineAuthMode::ApiKey,
            language: String::new(),
            enable_itn: true,
            enable_ddc: false,
            credential_mode: CredentialStorageMode::Keychain,
            api_key_env_var: String::new(),
            secondary_key_env_var: String::new(),
        }
    }
}

impl<'de> Deserialize<'de> for CloudASRConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(deserializer)?;
        let Some(obj) = v.as_object() else {
            return Err(serde::de::Error::custom("expected CloudASRConfig object"));
        };
        let mut cfg = Self::default();
        if let Some(x) = decode_field::<String>(obj, "endpoint") {
            cfg.endpoint = x;
        }
        if let Some(x) = decode_field::<String>(obj, "model") {
            cfg.model = x;
        }
        if let Some(x) = decode_field::<String>(obj, "resourceID") {
            cfg.resource_id = x;
        }
        if let Some(x) = decode_field::<VolcengineAuthMode>(obj, "volcAuthMode") {
            cfg.volc_auth_mode = x;
        }
        if let Some(x) = decode_field::<String>(obj, "language") {
            cfg.language = x;
        }
        if let Some(x) = decode_field::<bool>(obj, "enableITN") {
            cfg.enable_itn = x;
        }
        if let Some(x) = decode_field::<bool>(obj, "enableDDC") {
            cfg.enable_ddc = x;
        }
        if let Some(x) = decode_field::<CredentialStorageMode>(obj, "credentialMode") {
            cfg.credential_mode = x;
        }
        if let Some(x) = decode_field::<String>(obj, "apiKeyEnvVar") {
            cfg.api_key_env_var = x;
        }
        if let Some(x) = decode_field::<String>(obj, "secondaryKeyEnvVar") {
            cfg.secondary_key_env_var = x;
        }
        Ok(cfg)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ASREngineMode {
    #[default]
    #[serde(rename = "localQwenHTTP")]
    LocalQwenHTTP,
    #[serde(rename = "aliyunQwen")]
    AliyunQwen,
    #[serde(rename = "volcengineDoubao")]
    VolcengineDoubao,
    #[serde(rename = "googleGemini")]
    GoogleGemini,
    #[serde(rename = "googleCloudSTT")]
    GoogleCloudSTT,
    #[serde(rename = "openai")]
    OpenAI,
    #[serde(rename = "groq")]
    Groq,
    #[serde(rename = "deepgram")]
    Deepgram,
    #[serde(rename = "openAICompatibleCloud")]
    OpenAICompatibleCloud,
}

/// Alias matching the secret store / provider contract.
pub type ASRProviderKind = ASREngineMode;

impl ASREngineMode {
    pub const ALL: [Self; 9] = [
        Self::LocalQwenHTTP,
        Self::AliyunQwen,
        Self::VolcengineDoubao,
        Self::GoogleGemini,
        Self::GoogleCloudSTT,
        Self::OpenAI,
        Self::Groq,
        Self::Deepgram,
        Self::OpenAICompatibleCloud,
    ];

    pub const CLOUD_PROVIDERS: [Self; 8] = [
        Self::AliyunQwen,
        Self::VolcengineDoubao,
        Self::GoogleGemini,
        Self::GoogleCloudSTT,
        Self::OpenAI,
        Self::Groq,
        Self::Deepgram,
        Self::OpenAICompatibleCloud,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalQwenHTTP => "localQwenHTTP",
            Self::AliyunQwen => "aliyunQwen",
            Self::VolcengineDoubao => "volcengineDoubao",
            Self::GoogleGemini => "googleGemini",
            Self::GoogleCloudSTT => "googleCloudSTT",
            Self::OpenAI => "openai",
            Self::Groq => "groq",
            Self::Deepgram => "deepgram",
            Self::OpenAICompatibleCloud => "openAICompatibleCloud",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        match raw {
            "localQwenHTTP" => Some(Self::LocalQwenHTTP),
            "aliyunQwen" => Some(Self::AliyunQwen),
            "volcengineDoubao" => Some(Self::VolcengineDoubao),
            "googleGemini" => Some(Self::GoogleGemini),
            "googleCloudSTT" => Some(Self::GoogleCloudSTT),
            "openai" => Some(Self::OpenAI),
            "groq" => Some(Self::Groq),
            "deepgram" => Some(Self::Deepgram),
            "openAICompatibleCloud" => Some(Self::OpenAICompatibleCloud),
            _ => None,
        }
    }

    pub fn is_cloud(self) -> bool {
        self != Self::LocalQwenHTTP
    }

    pub fn short_title(self) -> String {
        match self {
            Self::LocalQwenHTTP => ui_text("本机千问"),
            Self::AliyunQwen => ui_text("阿里千问"),
            Self::VolcengineDoubao => ui_text("火山豆包"),
            Self::GoogleGemini => "Google Gemini".to_string(),
            Self::GoogleCloudSTT => "Google STT".to_string(),
            Self::OpenAI => "OpenAI".to_string(),
            Self::Groq => "Groq".to_string(),
            Self::Deepgram => "Deepgram".to_string(),
            Self::OpenAICompatibleCloud => ui_text("自定义兼容"),
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::LocalQwenHTTP => ui_text("本机千问 Qwen3-ASR 0.6B"),
            Self::AliyunQwen => ui_text("阿里千问 · 百炼（Qwen3-ASR）"),
            Self::VolcengineDoubao => ui_text("火山引擎 · 豆包语音（极速版）"),
            Self::GoogleGemini => "Google Gemini Audio".to_string(),
            Self::GoogleCloudSTT => "Google Cloud Speech-to-Text".to_string(),
            Self::OpenAI => "OpenAI Transcribe".to_string(),
            Self::Groq => "Groq Whisper Turbo".to_string(),
            Self::Deepgram => "Deepgram Nova-3".to_string(),
            Self::OpenAICompatibleCloud => ui_text("自定义 OpenAI 兼容接口"),
        }
    }

    pub fn subtitle(self) -> String {
        match self {
            Self::LocalQwenHTTP => ui_text("复用 127.0.0.1:8412 本机服务，免费离线、音频不出电脑"),
            Self::AliyunQwen => ui_text("阿里云百炼 qwen3-asr-flash，中文与方言准确度高，国内直连"),
            Self::VolcengineDoubao => ui_text("字节跳动豆包大模型极速识别，中文口语与中英混排表现优秀"),
            Self::GoogleGemini => ui_text("Gemini 原生多模态音频理解，中英混排与技术词强"),
            Self::GoogleCloudSTT => ui_text("Google Cloud 标准语音转写 v1，稳定支持普通话与英文混说"),
            Self::OpenAI => ui_text("gpt-4o-mini-transcribe / gpt-4o-transcribe，全球多语言高精度"),
            Self::Groq => ui_text("LPU 加速 Whisper Large v3 Turbo，响应极快、性价比高"),
            Self::Deepgram => ui_text("Nova-3 多语言低延迟识别，自带智能标点与格式整理"),
            Self::OpenAICompatibleCloud => ui_text("接入任意兼容 /audio/transcriptions 的云端或本机推理服务"),
        }
    }

    pub fn badge(self) -> String {
        match self {
            Self::LocalQwenHTTP => ui_text("免费 · 离线"),
            Self::AliyunQwen => ui_text("中文推荐"),
            Self::VolcengineDoubao => ui_text("口语强"),
            Self::GoogleGemini => ui_text("多模态"),
            Self::GoogleCloudSTT => ui_text("企业级"),
            Self::OpenAI => ui_text("高精度"),
            Self::Groq => ui_text("极速"),
            Self::Deepgram => ui_text("多语快"),
            Self::OpenAICompatibleCloud => ui_text("自定义"),
        }
    }

    pub fn console_url(self) -> Option<&'static str> {
        match self {
            Self::LocalQwenHTTP | Self::OpenAICompatibleCloud => None,
            Self::AliyunQwen => Some("https://bailian.console.aliyun.com/cn-beijing/model/settings/api-key"),
            Self::VolcengineDoubao => Some("https://console.volcengine.com/speech/app"),
            Self::GoogleGemini => Some("https://aistudio.google.com/apikey"),
            Self::GoogleCloudSTT => Some("https://console.cloud.google.com/apis/credentials"),
            Self::OpenAI => Some("https://platform.openai.com/api-keys"),
            Self::Groq => Some("https://console.groq.com/keys"),
            Self::Deepgram => Some("https://console.deepgram.com/"),
        }
    }

    pub fn console_label(self) -> String {
        match self {
            Self::AliyunQwen => ui_text("前往阿里云百炼获取 Key"),
            Self::VolcengineDoubao => ui_text("前往火山引擎控制台"),
            Self::GoogleGemini => ui_text("前往 Google AI Studio"),
            Self::GoogleCloudSTT => ui_text("前往 Google Cloud 控制台"),
            Self::OpenAI => ui_text("前往 OpenAI 控制台"),
            Self::Groq => ui_text("前往 Groq 控制台"),
            Self::Deepgram => ui_text("前往 Deepgram 控制台"),
            Self::LocalQwenHTTP | Self::OpenAICompatibleCloud => String::new(),
        }
    }

    pub fn preset_models(self) -> &'static [&'static str] {
        match self {
            Self::LocalQwenHTTP => &["Qwen3-ASR-0.6B"],
            Self::AliyunQwen => &[
                "qwen3-asr-flash",
                "qwen-audio-3.1-asr-flash",
                "qwen3-asr-flash-2025-09-08",
            ],
            Self::VolcengineDoubao => &["bigmodel"],
            Self::GoogleGemini => &["gemini-3.5-flash-lite"],
            Self::GoogleCloudSTT => &["default", "latest_long", "latest_short"],
            Self::OpenAI => &["gpt-4o-mini-transcribe", "gpt-4o-transcribe", "whisper-1"],
            Self::Groq => &["whisper-large-v3-turbo", "whisper-large-v3"],
            Self::Deepgram => &["nova-3", "nova-2"],
            Self::OpenAICompatibleCloud => &["gpt-4o-mini-transcribe", "whisper-1"],
        }
    }

    pub fn default_config(self) -> CloudASRConfig {
        match self {
            Self::LocalQwenHTTP => CloudASRConfig {
                endpoint: "http://127.0.0.1:8412".to_string(),
                model: "Qwen3-ASR-0.6B".to_string(),
                credential_mode: CredentialStorageMode::Environment,
                ..CloudASRConfig::default()
            },
            Self::AliyunQwen => CloudASRConfig {
                endpoint: "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions"
                    .to_string(),
                model: "qwen3-asr-flash".to_string(),
                api_key_env_var: "DASHSCOPE_API_KEY".to_string(),
                ..CloudASRConfig::default()
            },
            Self::VolcengineDoubao => CloudASRConfig {
                endpoint: "https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash"
                    .to_string(),
                model: "bigmodel".to_string(),
                resource_id: "volc.bigasr.auc_turbo".to_string(),
                volc_auth_mode: VolcengineAuthMode::ApiKey,
                api_key_env_var: "VOLC_ASR_API_KEY".to_string(),
                secondary_key_env_var: "VOLC_ASR_APP_KEY".to_string(),
                ..CloudASRConfig::default()
            },
            Self::GoogleGemini => CloudASRConfig {
                endpoint: "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
                    .to_string(),
                model: "gemini-3.5-flash-lite".to_string(),
                api_key_env_var: "GEMINI_API_KEY".to_string(),
                ..CloudASRConfig::default()
            },
            Self::GoogleCloudSTT => CloudASRConfig {
                endpoint: "https://speech.googleapis.com/v1/speech:recognize".to_string(),
                model: "default".to_string(),
                language: "cmn-Hans-CN".to_string(),
                api_key_env_var: "GOOGLE_STT_API_KEY".to_string(),
                ..CloudASRConfig::default()
            },
            Self::OpenAI => CloudASRConfig {
                endpoint: "https://api.openai.com/v1/audio/transcriptions".to_string(),
                model: "gpt-4o-mini-transcribe".to_string(),
                api_key_env_var: "OPENAI_API_KEY".to_string(),
                ..CloudASRConfig::default()
            },
            Self::Groq => CloudASRConfig {
                endpoint: "https://api.groq.com/openai/v1/audio/transcriptions".to_string(),
                model: "whisper-large-v3-turbo".to_string(),
                api_key_env_var: "GROQ_API_KEY".to_string(),
                ..CloudASRConfig::default()
            },
            Self::Deepgram => CloudASRConfig {
                endpoint: "https://api.deepgram.com/v1/listen".to_string(),
                model: "nova-3".to_string(),
                language: "multi".to_string(),
                api_key_env_var: "DEEPGRAM_API_KEY".to_string(),
                ..CloudASRConfig::default()
            },
            Self::OpenAICompatibleCloud => CloudASRConfig {
                endpoint: "https://api.openai.com/v1/audio/transcriptions".to_string(),
                model: "gpt-4o-mini-transcribe".to_string(),
                api_key_env_var: "OPENAI_API_KEY".to_string(),
                ..CloudASRConfig::default()
            },
        }
    }

    /// Validate the configured endpoint template before substituting the Gemini model
    /// or adding Deepgram query options.
    pub fn accepts_endpoint(self, endpoint: &str) -> bool {
        let raw = endpoint.trim();
        if matches!(self, Self::OpenAICompatibleCloud | Self::LocalQwenHTTP) {
            let Some(url) = EngineEndpoint::parse_config_endpoint(raw) else {
                return false;
            };
            return self == Self::OpenAICompatibleCloud
                || EngineEndpoint::is_literal_loopback(raw) && EngineEndpoint::loopback(&url);
        }
        if self == Self::AliyunQwen
            && raw == "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions"
        {
            return true;
        }
        raw == self.default_config().endpoint
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RewriteEngineMode {
    #[default]
    #[serde(rename = "localRules")]
    LocalRules,
    #[serde(rename = "openAICompatibleLLM")]
    OpenAICompatibleLLM,
}

impl RewriteEngineMode {
    pub const ALL: [Self; 2] = [Self::LocalRules, Self::OpenAICompatibleLLM];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalRules => "localRules",
            Self::OpenAICompatibleLLM => "openAICompatibleLLM",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::LocalRules => ui_text("本地安全规则引擎（推荐默认）"),
            Self::OpenAICompatibleLLM => ui_text("在线 LLM 文本润色（BYOK）"),
        }
    }

    pub fn subtitle(self) -> String {
        match self {
            Self::LocalRules => ui_text("低风险自动纠错与排版，高风险改写仅作建议，支持逐项撤销"),
            Self::OpenAICompatibleLLM => ui_text("仅发送纯文本（不传音频），支持百炼 Qwen / DeepSeek / 本地 Ollama"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HotkeyTriggerMode {
    #[default]
    Toggle,
    PushToTalk,
}

impl HotkeyTriggerMode {
    pub const ALL: [Self; 2] = [Self::Toggle, Self::PushToTalk];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::PushToTalk => "pushToTalk",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::Toggle => ui_text("按一下开始 / 再按结束"),
            Self::PushToTalk => ui_text("按住说话 / 松开识别"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerminalPaste {
    #[default]
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
}

impl TerminalPaste {
    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlV => "Ctrl+V",
            Self::CtrlShiftV => "Ctrl+Shift+V",
            Self::ShiftInsert => "Shift+Insert",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HotkeyPreset {
    #[default]
    OptionSpace,
    ControlShiftSpace,
    RightOptionHold,
    RightControlDoubleTap,
}

/// Shared with macOS. Modifier bits are Ctrl=1, Alt=2, Shift=4 and Win=8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomHotkey {
    pub key: u16,
    pub modifiers: u8,
    pub hold: bool,
}

impl CustomHotkey {
    pub const ESCAPE: Self = Self { key: 27, modifiers: 0, hold: false };

    pub fn is_modifier(self) -> bool {
        matches!(self.key, 91 | 92 | 160..=165)
    }

    pub fn is_valid(self) -> bool {
        self.modifiers < 16 && if self.is_modifier() {
            self.modifiers == 0
        } else {
            matches!(self.key, 8 | 9 | 13 | 32..=40 | 46 | 48..=57 | 65..=90 |
                     96..=107 | 109..=135 | 186..=192 | 219..=222)
        }
    }

    /// Modifiers that stay down while this key is held to talk.
    pub fn held_modifiers(self) -> u8 {
        if !self.hold { return 0; }
        match self.key {
            162 | 163 => 1,
            164 | 165 => 2,
            160 | 161 => 4,
            91 | 92 => 8,
            _ => self.modifiers,
        }
    }

    pub fn title(self) -> String {
        let mut label = String::new();
        for (mask, name) in [(1, "Ctrl+"), (2, "Alt+"), (4, "Shift+"), (8, "Win+")] {
            if self.modifiers & mask != 0 { label.push_str(name); }
        }
        let key = match self.key {
            27 => "Esc".to_owned(),
            48..=57 | 65..=90 => (self.key as u8 as char).to_string(),
            96..=105 => format!("Num {}", self.key - 96),
            112..=135 => format!("F{}", self.key - 111),
            160 => ui_text("左 Shift"), 161 => ui_text("右 Shift"),
            162 => ui_text("左 Ctrl"), 163 => ui_text("右 Ctrl"),
            164 => ui_text("左 Option").replace("Option", "Alt"),
            165 => ui_text("右 Option").replace("Option", "Alt"),
            91 => ui_text("左 Command").replace("Command", "Win"),
            92 => ui_text("右 Command").replace("Command", "Win"),
            key => match key {
                8 => "Backspace", 9 => "Tab", 13 => "Enter", 32 => "Space", 33 => "PgUp",
                34 => "PgDn", 35 => "End", 36 => "Home", 37 => "←", 38 => "↑", 39 => "→",
                40 => "↓", 46 => "Del", 106 => "Num *", 107 => "Num +", 109 => "Num -",
                110 => "Num .", 111 => "Num /", 186 => ";", 187 => "=", 188 => ",", 189 => "-",
                190 => ".", 191 => "/", 192 => "\x60", 219 => "[", 220 => "\\", 221 => "]",
                222 => "'", _ => "?",
            }.to_owned(),
        };
        label + &key
    }
}

impl HotkeyPreset {
    pub const ALL: [Self; 4] = [
        Self::RightOptionHold,
        Self::RightControlDoubleTap,
        Self::OptionSpace,
        Self::ControlShiftSpace,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OptionSpace => "optionSpace",
            Self::ControlShiftSpace => "controlShiftSpace",
            Self::RightOptionHold => "rightOptionHold",
            Self::RightControlDoubleTap => "rightControlDoubleTap",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::OptionSpace => ui_text("⌥ Space"),
            Self::ControlShiftSpace => ui_text("⌃⇧ Space"),
            Self::RightOptionHold => ui_text("右 Option（长按）"),
            Self::RightControlDoubleTap => ui_text("右 Ctrl × 2"),
        }
    }

    pub fn note(self) -> String {
        match self {
            Self::OptionSpace => ui_text("按一次开始，再按一次结束"),
            Self::ControlShiftSpace => ui_text("与大多数编辑器和输入法兼容"),
            Self::RightOptionHold => ui_text("按住说话，松开结束"),
            Self::RightControlDoubleTap => ui_text("双击开始，再双击结束"),
        }
    }

    pub fn key_names(self) -> String {
        match self {
            Self::OptionSpace => ui_text("Option + 空格键"),
            Self::ControlShiftSpace => ui_text("Control + Shift + 空格键"),
            Self::RightOptionHold | Self::RightControlDoubleTap => self.title(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppearanceMode {
    #[default]
    System,
    Light,
    Dark,
}

impl AppearanceMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn title(self) -> String {
        match self {
            Self::System => ui_text("跟随系统"),
            Self::Light => ui_text("浅色"),
            Self::Dark => ui_text("深色"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppPalette {
    #[default]
    Pearl,
    MonoWarmGray,
    WhiteOrange,
    WhiteViolet,
    WhiteBlue,
}

impl AppPalette {
    pub const ALL: [Self; 5] = [
        Self::Pearl,
        Self::MonoWarmGray,
        Self::WhiteOrange,
        Self::WhiteViolet,
        Self::WhiteBlue,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pearl => "pearl",
            Self::MonoWarmGray => "monoWarmGray",
            Self::WhiteOrange => "whiteOrange",
            Self::WhiteViolet => "whiteViolet",
            Self::WhiteBlue => "whiteBlue",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::Pearl => ui_text("珠"),
            Self::MonoWarmGray => ui_text("黑白 · 浅暖灰"),
            Self::WhiteOrange => ui_text("白瓷橙"),
            Self::WhiteViolet => ui_text("白瓷紫"),
            Self::WhiteBlue => ui_text("白瓷蓝"),
        }
    }

    pub fn subtitle(self) -> String {
        match self {
            Self::Pearl => ui_text("八种颜色"),
            Self::MonoWarmGray => ui_text("TaroBird 默认"),
            Self::WhiteOrange => ui_text("小鸟羽色"),
            Self::WhiteViolet => ui_text("芋泥尾羽"),
            Self::WhiteBlue => ui_text("清爽纯白"),
        }
    }
}

/// The eight colours of the pearl, in the order of the shader and of the phone keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PearlColour {
    #[default]
    Dawn,
    Sea,
    Jade,
    Peach,
    Violet,
    Amber,
    Moon,
    Smoke,
}

impl PearlColour {
    pub const ALL: [Self; 8] = [Self::Dawn, Self::Sea, Self::Jade, Self::Peach, Self::Violet, Self::Amber, Self::Moon, Self::Smoke];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn title(self) -> String {
        ui_text(match self {
            Self::Dawn => "霞",
            Self::Sea => "海",
            Self::Jade => "玉",
            Self::Peach => "桃",
            Self::Violet => "紫",
            Self::Amber => "琥珀",
            Self::Moon => "月白",
            Self::Smoke => "墨晶",
        })
    }
}

/// What is on the desktop under the pearl while somebody speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecordingLook {
    #[default]
    Ball,
    Bar,
}

impl RecordingLook {
    pub const ALL: [Self; 2] = [Self::Ball, Self::Bar];

    pub fn title(self) -> String {
        ui_text(match self {
            Self::Bar => "长条小球",
            Self::Ball => "大球",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PunctuationStyle {
    #[default]
    Standard,
    Spaced,
    Minimal,
}

impl PunctuationStyle {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Spaced, Self::Minimal];

    pub fn title(self) -> String {
        match self {
            Self::Standard => ui_text("标准标点"),
            Self::Spaced => ui_text("空格断句"),
            Self::Minimal => ui_text("极简留空"),
        }
    }

    pub fn badge(self) -> String {
        match self {
            Self::Standard => ui_text("默认"),
            Self::Spaced => ui_text("聊天风"),
            Self::Minimal => ui_text("全留空"),
        }
    }

    pub fn summary(self) -> String {
        match self {
            Self::Standard => ui_text("正常中文全角标点；聊天场景单句仍省略末尾句号。"),
            Self::Spaced => ui_text("逗号句号换成空格，问号感叹号照旧"),
            Self::Minimal => ui_text("逗号、句号、问号、感叹号都换成空格"),
        }
    }
}

/// Cleans up what the user typed into the private apps list so that it can actually match a process:
/// `C:\Tools\KeePass.exe` and `keepass` both become an executable name. macOS bundle identifiers are
/// kept as they are.
pub fn normalize_private_app_entry(raw: &str) -> Option<String> {
    let name = raw.trim().trim_matches(['"', '\'']);
    let name = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
    if name.is_empty() {
        return None;
    }
    Some(if name.contains('.') { name.to_string() } else { format!("{name}.exe") })
}

/// Indices of `apps` in the order the Windows app shows them: executables first, then macOS bundle
/// identifiers. The stored order is left alone so settings stay interchangeable with macOS.
pub fn private_app_display_order(apps: &[String]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..apps.len()).collect();
    order.sort_by_key(|&i| is_bundle_identifier(&apps[i]));
    order
}

/// `com.apple.Terminal` or `org.alacritty`, as opposed to `keepass.exe`.
pub fn is_bundle_identifier(app: &str) -> bool {
    let lower = app.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('.').filter(|p| !p.is_empty()).collect();
    !lower.ends_with(".exe") && (parts.len() >= 3 || (parts.len() == 2 && matches!(parts[0], "com" | "org" | "net" | "dev" | "io")))
}

const WINDOWS_PRIVATE_APPS: [&str; 11] = [
    "1password.exe",
    "keepass.exe",
    "keepassxc.exe",
    "bitwarden.exe",
    "windowsterminal.exe",
    "wt.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "credentialuibroker.exe",
    "mstsc.exe",
];

pub fn default_private_apps() -> Vec<String> {
    [
        // macOS bundle IDs, kept in step with AppSettings in Models.swift
        "com.apple.keychainaccess",
        "com.apple.Passwords",
        "com.agilebits.onepassword7",
        "com.1password.1password",
        "com.apple.Terminal",
        "com.googlecode.iterm2",
        "com.mitchellh.ghostty",
        "com.bitwarden.desktop",
        "org.keepassxc.keepassxc",
        "dev.warp.Warp-Stable",
        "net.kovidgoyal.kitty",
        "org.alacritty",
        "com.github.wez.wezterm",
        "com.termius.mac",
    ]
    .into_iter()
    .chain(WINDOWS_PRIVATE_APPS)
    .map(str::to_string)
    .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub palette: AppPalette,
    pub pearl: PearlColour,
    pub recording_look: RecordingLook,
    pub appearance_mode: AppearanceMode,
    pub asr_mode: ASREngineMode,
    #[serde(default)]
    pub xasr_inline_preview: bool,
    #[serde(rename = "localQwenURL")]
    pub local_qwen_url: String,
    pub asr_timeout_seconds: f64,

    pub allow_external_audio_upload: bool,
    pub consented_cloud_providers: Vec<String>,
    pub cloud_provider_configs: BTreeMap<String, CloudASRConfig>,
    pub custom_credential_endpoints: BTreeMap<String, String>,

    #[serde(rename = "cloudASREndpoint")]
    pub cloud_asr_endpoint: String,
    #[serde(rename = "cloudASRModel")]
    pub cloud_asr_model: String,
    #[serde(rename = "cloudASRKeyEnvVar")]
    pub cloud_asr_key_env_var: String,

    pub rewrite_mode: RewriteEngineMode,
    pub allow_external_text_polish: bool,
    #[serde(rename = "remoteLLMEndpoint")]
    pub remote_llm_endpoint: String,
    #[serde(rename = "remoteLLMModel")]
    pub remote_llm_model: String,
    #[serde(rename = "remoteLLMKeyEnvVar")]
    pub remote_llm_key_env_var: String,

    pub ai_polish_enabled: bool,
    #[serde(rename = "rewritePresetID")]
    pub rewrite_preset_id: String,
    pub rewrite_provider_configs: BTreeMap<String, crate::rewrite_presets::RewriteProviderConfig>,
    pub rewrite_trigger_mode: crate::rewrite_presets::RewriteTriggerMode,
    pub rewrite_intensity: crate::rewrite_presets::RewriteIntensity,
    pub rewrite_tone_style: crate::rewrite_presets::RewriteToneStyle,
    pub rewrite_custom_instruction: String,
    pub rewrite_min_chars: usize,
    pub rewrite_min_duration_seconds: u32,
    pub rewrite_direct_timeout_seconds: f64,

    #[serde(rename = "privateAppBundleIDs")]
    pub private_app_bundle_ids: Vec<String>,
    /// Written by the Mac app and passed through, so it does not add its defaults again.
    pub private_app_defaults_version: i64,
    pub windows_private_apps_added: bool,

    pub commit_style: CommitStyle,
    pub default_scene: SceneMode,

    #[serde(rename = "autoSpaceCJK")]
    pub auto_space_cjk: bool,
    pub normalize_punctuation: bool,
    pub punctuation_style: PunctuationStyle,
    pub punctuation_chat_only: bool,
    pub remove_fillers: bool,
    pub apply_self_correction: bool,
    pub auto_apply_high_risk_edits: bool,
    pub auto_bulleted_list: bool,
    pub enable_homophone_hints: bool,
    pub enable_fuzzy_pinyin: bool,
    pub enable_associations: bool,
    pub max_associations: usize,
    /// On since 0.11. It has a new name because every settings file had saved it as off, chosen or not.
    pub learn_chosen_homophones: bool,
    /// Watch the text we just typed for a short while and remember the words the owner replaces.
    pub learn_from_edits: bool,
    /// Correct words that sound almost like a lexicon term, unless they are ordinary words.
    pub fix_sound_alikes: bool,
    pub use_window_context: bool,
    /// Groups of the word pack the owner switched on or off. The others keep their default.
    #[serde(default)]
    pub word_pack_groups: std::collections::BTreeMap<String, bool>,
    /// Single words of the pack the owner does not want.
    #[serde(default)]
    pub word_pack_off: Vec<String>,
    pub restore_clipboard: bool,
    /// A line on the desktop after every insertion. The text itself is there to see, so it is off.
    #[serde(default)]
    pub show_paste_notice: bool,
    pub terminal_paste: TerminalPaste,
    /// Executables that receive the terminal paste shortcut instead of Ctrl+V. Editable in settings.
    #[serde(default)]
    pub terminal_process_names: Vec<String>,
    pub guard_focus_change: bool,

    pub hotkey_mode: HotkeyTriggerMode,
    pub hotkey_preset: HotkeyPreset,
    pub custom_hotkey: Option<CustomHotkey>,
    pub cancel_hotkey: Option<CustomHotkey>,
    pub use_custom_hotkey: bool,
    /// Extra keys that dictate straight into a translation or a style. None has a key until the user records one.
    pub dictation_shortcuts: Vec<DictationShortcut>,
    /// The language ordinary dictation is translated into. None inserts what was said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dictation_translation: Option<crate::dictation_action::TranslationLanguage>,
    #[serde(rename = "showFloatingHUD")]
    pub show_floating_hud: bool,
    pub has_completed_onboarding: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            palette: AppPalette::Pearl,
            pearl: PearlColour::Dawn,
            recording_look: RecordingLook::Ball,
            appearance_mode: AppearanceMode::System,
            asr_mode: ASREngineMode::LocalQwenHTTP,
            xasr_inline_preview: false,
            // Nothing on Linux serves the shared Qwen port, and SenseVoice is what its guide installs.
            local_qwen_url: if cfg!(target_os = "linux") { "http://127.0.0.1:18413" } else { "http://127.0.0.1:8412" }.to_string(),
            asr_timeout_seconds: 25.0,

            allow_external_audio_upload: false,
            consented_cloud_providers: Vec::new(),
            cloud_provider_configs: BTreeMap::new(),
            custom_credential_endpoints: BTreeMap::new(),

            cloud_asr_endpoint: "https://api.openai.com/v1/audio/transcriptions".to_string(),
            cloud_asr_model: "gpt-4o-mini-transcribe".to_string(),
            cloud_asr_key_env_var: "OPENAI_API_KEY".to_string(),

            rewrite_mode: RewriteEngineMode::LocalRules,
            allow_external_text_polish: false,
            remote_llm_endpoint:
                "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions".to_string(),
            remote_llm_model: "qwen3.8-flash".to_string(),
            remote_llm_key_env_var: "DASHSCOPE_API_KEY".to_string(),

            ai_polish_enabled: false,
            rewrite_preset_id: "deepseek".to_string(),
            rewrite_provider_configs: BTreeMap::new(),
            rewrite_trigger_mode: crate::rewrite_presets::RewriteTriggerMode::Always,
            rewrite_intensity: crate::rewrite_presets::RewriteIntensity::Natural,
            rewrite_tone_style: crate::rewrite_presets::RewriteToneStyle::None,
            rewrite_custom_instruction: String::new(),
            rewrite_min_chars: 60,
            rewrite_min_duration_seconds: 10,
            rewrite_direct_timeout_seconds: 2.5,

            private_app_bundle_ids: default_private_apps(),
            private_app_defaults_version: 1,
            windows_private_apps_added: true,

            commit_style: CommitStyle::DirectWithUndo,
            default_scene: SceneMode::Auto,

            auto_space_cjk: true,
            normalize_punctuation: true,
            punctuation_style: PunctuationStyle::Standard,
            punctuation_chat_only: false,
            remove_fillers: true,
            apply_self_correction: true,
            auto_apply_high_risk_edits: false,
            auto_bulleted_list: true,
            enable_homophone_hints: true,
            enable_fuzzy_pinyin: true,
            enable_associations: true,
            max_associations: 5,
            learn_chosen_homophones: true,
            learn_from_edits: true,
            fix_sound_alikes: true,
            use_window_context: true,
            word_pack_groups: Default::default(),
            word_pack_off: Vec::new(),
            restore_clipboard: true,
            show_paste_notice: false,
            terminal_paste: TerminalPaste::default(),
            terminal_process_names: default_terminal_processes(),
            guard_focus_change: true,

            hotkey_mode: HotkeyTriggerMode::Toggle,
            hotkey_preset: HotkeyPreset::OptionSpace,
            custom_hotkey: None,
            cancel_hotkey: None,
            use_custom_hotkey: false,
            dictation_shortcuts: DictationShortcut::STANDARD.to_vec(),
            dictation_translation: None,
            show_floating_hud: true,
            has_completed_onboarding: false,
        }
    }
}

impl AppSettings {
    pub fn effective_punctuation_style(&self, scene: SceneMode) -> PunctuationStyle {
        self.punctuation_style_for(scene, None)
    }

    /// Dropping punctuation is a Chinese chat habit. Other languages keep theirs.
    pub fn punctuation_style_for(&self, scene: SceneMode, action: Option<DictationAction>) -> PunctuationStyle {
        if self.punctuation_style == PunctuationStyle::Standard
            || action.and_then(DictationAction::language).is_some_and(|l| l != TranslationLanguage::Chinese)
        {
            return PunctuationStyle::Standard;
        }
        if scene == SceneMode::Coding {
            return PunctuationStyle::Standard;
        }
        if self.punctuation_chat_only && scene != SceneMode::Chat {
            return PunctuationStyle::Standard;
        }
        self.punctuation_style
    }

    pub fn credential_matches_endpoint(&self, mode: ASREngineMode, config: &CloudASRConfig) -> bool {
        mode != ASREngineMode::OpenAICompatibleCloud
            || config.credential_mode == CredentialStorageMode::Environment
            || self
                .custom_credential_endpoints
                .get(config.credential_mode.as_str())
                .map(String::as_str)
                == Some(config.endpoint.as_str())
    }

    pub fn cloud_config(&self, mode: ASREngineMode) -> CloudASRConfig {
        if let Some(saved) = self.cloud_provider_configs.get(mode.as_str()) {
            return saved.clone();
        }
        if mode == ASREngineMode::OpenAICompatibleCloud {
            let mut base = mode.default_config();
            base.endpoint = self.cloud_asr_endpoint.clone();
            base.model = self.cloud_asr_model.clone();
            base.api_key_env_var = self.cloud_asr_key_env_var.clone();
            return base;
        }
        mode.default_config()
    }

    /// Safely updates a cloud provider's config.
    /// If the endpoint changes: clears upload consent for that provider and, for
    /// `OpenAICompatibleCloud`, an unchanged `api_key_env_var`. A saved key stays with the address it
    /// was saved for, see `credential_matches_endpoint`.
    pub fn set_cloud_config(&mut self, mode: ASREngineMode, mut config: CloudASRConfig) {
        // Such an address cannot be used, and a key pasted into it would end up in settings.json.
        if !mode.is_cloud() || has_query_or_userinfo(&config.endpoint) {
            return;
        }
        let previous = self.cloud_config(mode);
        if config.endpoint != previous.endpoint {
            self.set_upload_consent(mode, false);
            if mode == ASREngineMode::OpenAICompatibleCloud && config.api_key_env_var == previous.api_key_env_var {
                config.api_key_env_var.clear();
            }
        }

        self.cloud_provider_configs
            .insert(mode.as_str().to_string(), config.clone());
        if mode == ASREngineMode::OpenAICompatibleCloud {
            self.cloud_asr_endpoint = config.endpoint;
            self.cloud_asr_model = config.model;
            self.cloud_asr_key_env_var = config.api_key_env_var;
        }
    }

    pub fn bind_custom_credential_endpoint(
        &mut self,
        storage: CredentialStorageMode,
        endpoint: impl Into<String>,
    ) {
        if storage != CredentialStorageMode::Environment {
            self.custom_credential_endpoints
                .insert(storage.as_str().to_string(), endpoint.into());
        }
    }

    pub fn clear_custom_credential_endpoint(&mut self, storage: CredentialStorageMode) {
        self.custom_credential_endpoints.remove(storage.as_str());
    }

    /// Safely updates `remote_llm_endpoint`. Rejects `?`, `#`, `@`.
    /// When changed, clears `allow_external_text_polish` and `remote_llm_key_env_var`.
    pub fn set_remote_llm_endpoint(&mut self, endpoint: impl Into<String>) -> Result<bool, ASRError> {
        let next = endpoint.into().trim().to_string();
        if next.contains(['?', '#', '@']) {
            return Err(ASRError::InvalidEndpoint(next));
        }
        if next == self.remote_llm_endpoint {
            return Ok(false);
        }
        self.remote_llm_endpoint = next;
        self.allow_external_text_polish = false;
        self.remote_llm_key_env_var.clear();
        Ok(true)
    }

    /// Safely updates `local_qwen_url`. Rejects `?`, `#`, `@`.
    pub fn set_local_qwen_url(&mut self, url: impl Into<String>) -> Result<bool, ASRError> {
        let next = url.into().trim().to_string();
        if next.contains(['?', '#', '@']) {
            return Err(ASRError::InvalidEndpoint(next));
        }
        if next == self.local_qwen_url {
            return Ok(false);
        }
        self.local_qwen_url = next;
        Ok(true)
    }

    /// Platform-backed secret storage contract (e.g., Windows Credential Manager).
    pub fn active_rewrite_preset(&self) -> &'static crate::rewrite_presets::RewritePreset {
        crate::rewrite_presets::RewritePresetCatalog::shared().preset(&self.rewrite_preset_id)
    }

    pub fn rewrite_config(
        &self,
        preset_id: Option<&str>,
    ) -> crate::rewrite_presets::RewriteProviderConfig {
        let id = preset_id.unwrap_or(&self.rewrite_preset_id);
        let preset = crate::rewrite_presets::RewritePresetCatalog::shared().preset(id);
        if let Some(saved) = self.rewrite_provider_configs.get(id) {
            let mut cfg = saved.clone();
            if cfg.legacy_endpoint.is_none() && cfg.api_key_env_var.trim().is_empty() && !preset.env_var.is_empty() {
                cfg.api_key_env_var = preset.env_var.clone();
            }
            return cfg;
        }
        preset.default_config()
    }

    pub fn effective_rewrite_endpoint(
        &self,
        preset_id: Option<&str>,
        config_override: Option<&crate::rewrite_presets::RewriteProviderConfig>,
    ) -> String {
        let id = preset_id.unwrap_or(&self.rewrite_preset_id);
        let preset = crate::rewrite_presets::RewritePresetCatalog::shared().preset(id);
        let owned;
        let cfg = match config_override {
            Some(c) => c,
            None => {
                owned = self.rewrite_config(Some(id));
                &owned
            }
        };
        let raw = cfg.endpoint.trim();
        if raw.is_empty() {
            preset.endpoint.trim().to_string()
        } else {
            raw.to_string()
        }
    }

    /// The speech key may only go to a host that already receives it.
    pub fn can_reuse_speech_key(
        &self,
        preset_id: Option<&str>,
        config: Option<&crate::rewrite_presets::RewriteProviderConfig>,
    ) -> bool {
        let id = preset_id.unwrap_or(&self.rewrite_preset_id);
        let preset = crate::rewrite_presets::RewritePresetCatalog::shared().preset(id);
        let Some(mode) = preset.reusable_asr() else {
            return false;
        };
        let host = |address: &str| {
            Url::parse(address.trim()).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        };
        let Some(target) = host(&self.effective_rewrite_endpoint(Some(id), config)) else {
            return false;
        };
        [&preset.endpoint, &self.cloud_config(mode).endpoint]
            .into_iter()
            .any(|known| host(known).as_ref() == Some(&target))
    }

    pub fn set_rewrite_config(
        &mut self,
        config: crate::rewrite_presets::RewriteProviderConfig,
        preset_id: Option<&str>,
    ) {
        let id = preset_id.unwrap_or(&self.rewrite_preset_id).to_string();
        if config.endpoint.contains(['?', '#', '@']) { return; }
        let old = self.rewrite_config(Some(&id));
        let prior = self.effective_rewrite_endpoint(Some(&id), Some(&old));
        let mut config = config;
        config.legacy_endpoint = old.legacy_endpoint;
        if self.effective_rewrite_endpoint(Some(&id), Some(&config)) != prior {
            let original = config.legacy_endpoint.get_or_insert(prior);
            if original.contains(['?', '#', '@']) {
                original.clear();
            }
            config.reuse_asr_key = false;
            if config.api_key_env_var == old.api_key_env_var { config.api_key_env_var.clear(); }
        }
        self.rewrite_provider_configs.insert(id.clone(), config.clone());
        if id == self.rewrite_preset_id {
            self.sync_legacy_rewrite_fields(Some(&config));
        }
    }

    pub fn select_rewrite_preset(&mut self, preset_id: &str) {
        let preset = crate::rewrite_presets::RewritePresetCatalog::shared().preset(preset_id);
        self.rewrite_preset_id = preset.id.clone();
        let cfg = self.rewrite_config(Some(&preset.id));
        self.sync_legacy_rewrite_fields(Some(&cfg));
    }

    pub fn sync_legacy_rewrite_fields(
        &mut self,
        config: Option<&crate::rewrite_presets::RewriteProviderConfig>,
    ) {
        let owned;
        let cfg = match config {
            Some(c) => c,
            None => {
                owned = self.rewrite_config(None);
                &owned
            }
        };
        let ep = self.effective_rewrite_endpoint(Some(&self.rewrite_preset_id), Some(cfg));
        let is_loopback = EngineEndpoint::parse_allowed(&ep)
            .map(|u| EngineEndpoint::loopback(&u))
            .unwrap_or_else(|| cfg.is_loopback_endpoint());
        self.remote_llm_endpoint = ep;
        self.remote_llm_model = cfg.model.clone();
        self.remote_llm_key_env_var = cfg.api_key_env_var.clone();
        self.rewrite_mode = if self.ai_polish_enabled {
            RewriteEngineMode::OpenAICompatibleLLM
        } else {
            RewriteEngineMode::LocalRules
        };
        if self.ai_polish_enabled && !is_loopback {
            self.allow_external_text_polish = true;
        }
    }

    pub fn is_upload_consented(&self, mode: ASREngineMode) -> bool {
        mode.is_cloud()
            && self.allow_external_audio_upload
            && self
                .consented_cloud_providers
                .iter()
                .any(|m| m == mode.as_str())
    }

    pub fn set_upload_consent(&mut self, mode: ASREngineMode, allowed: bool) {
        if !mode.is_cloud() {
            return;
        }
        if allowed {
            if !mode.accepts_endpoint(&self.cloud_config(mode).endpoint) {
                return;
            }
            if !self
                .consented_cloud_providers
                .iter()
                .any(|m| m == mode.as_str())
            {
                self.consented_cloud_providers
                    .push(mode.as_str().to_string());
            }
            self.allow_external_audio_upload = true;
        } else {
            self.consented_cloud_providers
                .retain(|m| m != mode.as_str());
            if self.consented_cloud_providers.is_empty() {
                self.allow_external_audio_upload = false;
            }
        }
    }

    pub fn is_terminal_process(&self, executable: &str) -> bool {
        crate::terminal_processes::is_terminal_process_name(executable, &self.terminal_process_names)
    }

    pub fn is_private_app(&self, bundle_id: &str) -> bool {
        let target = normalize_private_app_entry(bundle_id);
        self.private_app_bundle_ids.iter().any(|p| {
            p.eq_ignore_ascii_case(bundle_id)
                || normalize_private_app_entry(p).is_some_and(|norm| {
                    norm.eq_ignore_ascii_case(bundle_id)
                        || target.as_deref().is_some_and(|t| norm.eq_ignore_ascii_case(t))
                })
        })
    }

    pub fn active_hotkey(&self) -> Option<CustomHotkey> {
        self.custom_hotkey.filter(|_| self.use_custom_hotkey)
    }

    pub fn conflicts_with_trigger(&self, key: CustomHotkey) -> bool {
        let (code, modifiers, hold) = self.active_hotkey().map_or_else(|| match self.hotkey_preset {
            HotkeyPreset::OptionSpace => (32, 2, false),
            HotkeyPreset::ControlShiftSpace => (32, 5, false),
            HotkeyPreset::RightOptionHold => (165, 0, true),
            HotkeyPreset::RightControlDoubleTap => (163, 0, false),
        }, |k| (k.key, k.modifiers, k.hold));
        code == key.key && (modifiers == key.modifiers || hold)
    }

    pub fn active_cancel_hotkey(&self) -> CustomHotkey {
        self.cancel_hotkey.filter(|k| k.is_valid() && !self.conflicts_with_trigger(*k))
            .unwrap_or(CustomHotkey::ESCAPE)
    }

    pub fn hotkey_title(&self) -> String {
        self.active_hotkey().map_or_else(|| self.hotkey_preset.title(), CustomHotkey::title)
    }

    pub fn set_custom_hotkey(&mut self, shortcut: CustomHotkey) {
        if shortcut.is_valid() {
            self.custom_hotkey = Some(shortcut);
            self.use_custom_hotkey = true;
            self.hotkey_mode = if shortcut.hold { HotkeyTriggerMode::PushToTalk } else { HotkeyTriggerMode::Toggle };
        }
    }

    pub fn set_hotkey_preset(&mut self, preset: HotkeyPreset) {
        self.use_custom_hotkey = false;
        self.hotkey_preset = preset;
        self.hotkey_mode = if preset == HotkeyPreset::RightOptionHold {
            HotkeyTriggerMode::PushToTalk
        } else {
            HotkeyTriggerMode::Toggle
        };
    }
}

fn decode_field<T: for<'de> Deserialize<'de>>(
    obj: &serde_json::Map<String, Value>,
    key: &str,
) -> Option<T> {
    obj.get(key)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

impl<'de> Deserialize<'de> for AppSettings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(deserializer)?;
        let Some(obj) = v.as_object() else {
            return Err(serde::de::Error::custom("expected AppSettings object"));
        };
        let mut s = Self::default();
        if let Some(x) = decode_field(obj, "palette") {
            s.palette = x;
        }
        // There is only the pearl now. Who had chosen one of the older colours gets the ball closest to it.
        let closest = match s.palette {
            AppPalette::WhiteOrange => PearlColour::Amber,
            AppPalette::WhiteViolet => PearlColour::Violet,
            AppPalette::WhiteBlue => PearlColour::Sea,
            AppPalette::Pearl | AppPalette::MonoWarmGray => s.pearl,
        };
        s.pearl = decode_field(obj, "pearl").unwrap_or(closest);
        s.palette = AppPalette::Pearl;
        if let Some(x) = decode_field(obj, "recordingLook") {
            s.recording_look = x;
        }
        if let Some(x) = decode_field(obj, "appearanceMode") {
            s.appearance_mode = x;
        }
        if let Some(x) = decode_field(obj, "asrMode") {
            s.asr_mode = x;
        }
        s.xasr_inline_preview = decode_field(obj, "xasrInlinePreview").unwrap_or(false);
        if let Some(x) = decode_field(obj, "localQwenURL") {
            s.local_qwen_url = x;
        }
        if let Some(x) = decode_field::<f64>(obj, "asrTimeoutSeconds") {
            s.asr_timeout_seconds = x.clamp(5.0, 600.0);
        }
        if let Some(x) = decode_field(obj, "allowExternalAudioUpload") {
            s.allow_external_audio_upload = x;
        }

        let has_consented = obj.contains_key("consentedCloudProviders");
        let has_configs = obj.contains_key("cloudProviderConfigs");
        let decoded_consented: Option<Vec<String>> = decode_field(obj, "consentedCloudProviders");
        if let Some(list) = decoded_consented {
            let unique: BTreeSet<String> = list.into_iter().collect();
            s.consented_cloud_providers = unique.into_iter().collect();
        } else if !has_consented
            && !has_configs
            && s.allow_external_audio_upload
            && s.asr_mode == ASREngineMode::OpenAICompatibleCloud
        {
            if let Some(legacy_ep) = decode_field::<String>(obj, "cloudASREndpoint") {
                if s.asr_mode.accepts_endpoint(&legacy_ep) {
                    s.consented_cloud_providers = vec![s.asr_mode.as_str().to_string()];
                }
            }
        }

        let decoded_configs: Option<BTreeMap<String, CloudASRConfig>> =
            decode_field(obj, "cloudProviderConfigs");
        if let Some(ref cfgs) = decoded_configs {
            s.cloud_provider_configs = cfgs.clone();
        } else if has_configs {
            s.consented_cloud_providers.clear();
            s.allow_external_audio_upload = false;
        }

        if let Some(x) = decode_field(obj, "customCredentialEndpoints") {
            s.custom_credential_endpoints = x;
        }
        if let Some(x) = decode_field(obj, "cloudASREndpoint") {
            s.cloud_asr_endpoint = x;
        }
        for config in s.cloud_provider_configs.values_mut() {
            if has_query_or_userinfo(&config.endpoint) {
                config.endpoint.clear();
            }
        }
        if has_query_or_userinfo(&s.cloud_asr_endpoint) {
            s.cloud_asr_endpoint.clear();
        }
        s.custom_credential_endpoints.retain(|_, endpoint| !has_query_or_userinfo(endpoint));
        if let Some(x) = decode_field(obj, "cloudASRModel") {
            s.cloud_asr_model = x;
        }
        if let Some(x) = decode_field(obj, "cloudASRKeyEnvVar") {
            s.cloud_asr_key_env_var = x;
        }
        if decoded_configs.is_none() && obj.contains_key("cloudASRKeyEnvVar") {
            let mut migrated = ASREngineMode::OpenAICompatibleCloud.default_config();
            migrated.endpoint = s.cloud_asr_endpoint.clone();
            migrated.model = s.cloud_asr_model.clone();
            migrated.api_key_env_var = s.cloud_asr_key_env_var.clone();
            migrated.credential_mode = CredentialStorageMode::Environment;
            s.cloud_provider_configs.insert(
                ASREngineMode::OpenAICompatibleCloud.as_str().to_string(),
                migrated,
            );
        }

        if let Some(x) = decode_field(obj, "rewriteMode") {
            s.rewrite_mode = x;
        }
        if let Some(x) = decode_field(obj, "allowExternalTextPolish") {
            s.allow_external_text_polish = x;
        }
        if let Some(x) = decode_field(obj, "remoteLLMEndpoint") {
            s.remote_llm_endpoint = x;
        }
        if let Some(x) = decode_field::<String>(obj, "remoteLLMModel") {
            s.remote_llm_model = if x.trim().eq_ignore_ascii_case("qwen-turbo") {
                "qwen3.8-flash".to_string()
            } else {
                x
            };
        }
        if let Some(x) = decode_field(obj, "remoteLLMKeyEnvVar") {
            s.remote_llm_key_env_var = x;
        }

        let decoded_ai_enabled = decode_field::<bool>(obj, "aiPolishEnabled");
        let decoded_preset_id = decode_field::<String>(obj, "rewritePresetID");
        if let Some(configs) = decode_field(obj, "rewriteProviderConfigs") {
            s.rewrite_provider_configs = configs;
        }
        if let Some(enabled) = decoded_ai_enabled {
            s.ai_polish_enabled = enabled;
        } else {
            s.ai_polish_enabled = s.rewrite_mode == RewriteEngineMode::OpenAICompatibleLLM;
        }
        if let Some(pid) = decoded_preset_id.filter(|p| !p.trim().is_empty()) {
            s.rewrite_preset_id = pid;
        } else if decoded_ai_enabled.is_none()
            && s.rewrite_mode == RewriteEngineMode::OpenAICompatibleLLM
        {
            let catalog = crate::rewrite_presets::RewritePresetCatalog::shared();
            let matched = catalog.match_preset_for_endpoint(&s.remote_llm_endpoint);
            let target_id = matched.map(|p| p.id.as_str()).unwrap_or("custom").to_string();
            s.rewrite_preset_id = target_id.clone();
            if !s.rewrite_provider_configs.contains_key(&target_id) {
                let mut migrated = matched.unwrap_or_else(|| catalog.custom_preset()).default_config();
                if !s.remote_llm_endpoint.trim().is_empty() {
                    migrated.endpoint = s.remote_llm_endpoint.clone();
                }
                if !s.remote_llm_model.trim().is_empty() {
                    migrated.model = s.remote_llm_model.clone();
                }
                migrated.credential_mode = CredentialStorageMode::Environment;
                migrated.api_key_env_var = s.remote_llm_key_env_var.clone();
                s.rewrite_provider_configs.insert(target_id, migrated);
            }
        }
        if let Some(mode) = decode_field(obj, "rewriteTriggerMode") {
            s.rewrite_trigger_mode = mode;
        }
        if let Some(intensity) = decode_field(obj, "rewriteIntensity") {
            s.rewrite_intensity = intensity;
        }
        if let Some(tone) = decode_field(obj, "rewriteToneStyle") {
            s.rewrite_tone_style = tone;
        }
        if let Some(custom) = decode_field::<String>(obj, "rewriteCustomInstruction") {
            s.rewrite_custom_instruction = custom.chars().take(200).collect();
        }
        if let Some(min_chars) = decode_field::<usize>(obj, "rewriteMinChars") {
            s.rewrite_min_chars = min_chars.clamp(1, 1500);
        }
        if let Some(min_dur) = decode_field::<u32>(obj, "rewriteMinDurationSeconds") {
            s.rewrite_min_duration_seconds = min_dur.clamp(1, 180);
        }
        if let Some(timeout) = decode_field::<f64>(obj, "rewriteDirectTimeoutSeconds") {
            if timeout.is_finite() {
                s.rewrite_direct_timeout_seconds = timeout.clamp(0.5, 10.0);
            }
        }
        if let Some(x) = decode_field(obj, "privateAppBundleIDs") {
            s.private_app_bundle_ids = x;
            s.private_app_defaults_version = decode_field(obj, "privateAppDefaultsVersion").unwrap_or(0);
            s.windows_private_apps_added = decode_field(obj, "windowsPrivateAppsAdded").unwrap_or(false);
            // Settings written on a Mac name no Windows program, which would leave every password
            // manager and terminal here unprotected. A list the user emptied on Windows stays empty.
            let has_windows = s.private_app_bundle_ids.iter().any(|a| a.to_ascii_lowercase().ends_with(".exe"));
            if !has_windows && !s.windows_private_apps_added {
                s.private_app_bundle_ids.extend(WINDOWS_PRIVATE_APPS.map(str::to_string));
            }
            s.windows_private_apps_added = true;
        }
        if let Some(x) = decode_field(obj, "commitStyle") {
            s.commit_style = x;
        }
        if let Some(x) = decode_field(obj, "defaultScene") {
            s.default_scene = x;
        }
        if let Some(x) = decode_field(obj, "autoSpaceCJK") {
            s.auto_space_cjk = x;
        }
        if let Some(x) = decode_field(obj, "normalizePunctuation") {
            s.normalize_punctuation = x;
        }
        if let Some(x) = decode_field(obj, "punctuationStyle") {
            s.punctuation_style = x;
        }
        if let Some(x) = decode_field(obj, "punctuationChatOnly") {
            s.punctuation_chat_only = x;
        }
        if let Some(x) = decode_field(obj, "removeFillers") {
            s.remove_fillers = x;
        }
        if let Some(x) = decode_field(obj, "applySelfCorrection") {
            s.apply_self_correction = x;
        }
        if let Some(x) = decode_field(obj, "autoApplyHighRiskEdits") {
            s.auto_apply_high_risk_edits = x;
        }
        if let Some(x) = decode_field(obj, "autoBulletedList") {
            s.auto_bulleted_list = x;
        }
        if let Some(x) = decode_field(obj, "enableHomophoneHints") {
            s.enable_homophone_hints = x;
        }
        if let Some(x) = decode_field(obj, "enableFuzzyPinyin") {
            s.enable_fuzzy_pinyin = x;
        }
        if let Some(x) = decode_field(obj, "enableAssociations") {
            s.enable_associations = x;
        }
        if let Some(x) = decode_field::<usize>(obj, "maxAssociations") {
            s.max_associations = x.min(20);
        }
        if let Some(x) = decode_field(obj, "learnChosenHomophones") {
            s.learn_chosen_homophones = x;
        }
        if let Some(x) = decode_field(obj, "learnFromEdits") {
            s.learn_from_edits = x;
        }
        if let Some(x) = decode_field(obj, "fixSoundAlikes") {
            s.fix_sound_alikes = x;
        }
        if let Some(x) = decode_field(obj, "useWindowContext") {
            s.use_window_context = x;
        }
        if let Some(x) = decode_field(obj, "wordPackGroups") {
            s.word_pack_groups = x;
        }
        if let Some(x) = decode_field(obj, "wordPackOff") {
            s.word_pack_off = x;
        }
        if let Some(x) = decode_field(obj, "restoreClipboard") {
            s.restore_clipboard = x;
        }
        if let Some(x) = decode_field(obj, "showPasteNotice") {
            s.show_paste_notice = x;
        }
        if let Some(x) = decode_field(obj, "terminalPaste") {
            s.terminal_paste = x;
        }
        if let Some(x) = decode_field(obj, "terminalProcessNames") {
            s.terminal_process_names = x;
        }
        if let Some(x) = decode_field(obj, "guardFocusChange") {
            s.guard_focus_change = x;
        }
        if let Some(x) = decode_field(obj, "hotkeyPreset") {
            s.hotkey_preset = x;
        }
        s.cancel_hotkey = decode_field::<CustomHotkey>(obj, "cancelHotkey")
            .filter(|k| k.is_valid()).map(|k| CustomHotkey { hold: false, ..k });
        s.custom_hotkey = decode_field::<CustomHotkey>(obj, "customHotkey").filter(|k| k.is_valid());
        s.use_custom_hotkey = s.custom_hotkey.is_some() && decode_field(obj, "useCustomHotkey").unwrap_or(false);
        if let Some(saved) = decode_field(obj, "dictationShortcuts") {
            s.dictation_shortcuts = DictationShortcut::restored(saved);
        }
        s.dictation_translation = decode_field(obj, "dictationTranslation");
        s.hotkey_mode = if s.active_hotkey().map_or(s.hotkey_preset == HotkeyPreset::RightOptionHold, |k| k.hold) {
            HotkeyTriggerMode::PushToTalk
        } else {
            HotkeyTriggerMode::Toggle
        };
        if let Some(x) = decode_field(obj, "showFloatingHUD") {
            s.show_floating_hud = x;
        }
        if let Some(x) = decode_field(obj, "hasCompletedOnboarding") {
            s.has_completed_onboarding = x;
        }
        Ok(s)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiPreferences {
    pub github_invitation_shown: bool,
    pub interface_language: InterfaceLanguage,
    pub automatically_check_for_updates: bool,
    #[serde(with = "iso8601_utc_opt", skip_serializing_if = "Option::is_none")]
    pub last_release_check: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_release: Option<crate::update_check::ReleaseInfo>,
    /// When the owner was last asked about doubtful words.
    #[serde(with = "iso8601_utc_opt", skip_serializing_if = "Option::is_none")]
    pub learning_doubts_asked_at: Option<DateTime<Utc>>,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            interface_language: InterfaceLanguage::System,
            github_invitation_shown: false,
            automatically_check_for_updates: true,
            last_release_check: None,
            cached_release: None,
            learning_doubts_asked_at: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LocalServiceState {
    Offline,
    Loading,
    Busy,
    Conflict,
    Failed,
    Shared,
    Resident,
    ResidentWithConflict,
}

impl LocalServiceState {
    pub fn has_conflict(self) -> bool {
        matches!(self, Self::Conflict | Self::ResidentWithConflict)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineHealth {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_state: Option<LocalServiceState>,
    #[serde(default)]
    pub is_sense_voice: bool,
    #[serde(default)]
    pub is_xasr: bool,
    #[serde(default)]
    pub is_paraformer: bool,
    #[serde(default)]
    pub is_tiny_asr: bool,
    #[serde(skip)]
    pub supports_xasr_preview: bool,
    pub is_healthy: bool,
    pub location: EngineLocation,
    pub title: String,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<i64>,
    #[serde(with = "iso8601_utc")]
    pub checked_at: DateTime<Utc>,
}

impl EngineHealth {
    pub fn new(
        is_healthy: bool,
        location: EngineLocation,
        title: impl Into<String>,
        detail: impl Into<String>,
        latency_ms: Option<i64>,
        local_state: Option<LocalServiceState>,
    ) -> Self {
        Self {
            local_state,
            is_sense_voice: false,
            is_xasr: false,
            is_paraformer: false,
            is_tiny_asr: false,
            supports_xasr_preview: false,
            is_healthy,
            location,
            title: title.into(),
            detail: detail.into(),
            latency_ms,
            checked_at: Utc::now(),
        }
    }

    /// Product name of the model that answered. `None` for Qwen3-ASR and cloud services.
    pub fn model_label(&self) -> Option<&'static str> {
        if self.is_xasr {
            Some("X-ASR")
        } else if self.is_tiny_asr {
            Some("TinyASR")
        } else if self.is_paraformer {
            Some("Paraformer")
        } else if self.is_sense_voice {
            Some("SenseVoice")
        } else {
            None
        }
    }

    pub fn unknown() -> Self {
        Self::new(
            false,
            EngineLocation::Local,
            ui_text("待检测"),
            ui_text("尚未检测识别服务"),
            None,
            None,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LexiconExportBundle {
    pub version: i32,
    #[serde(with = "iso8601_utc")]
    pub exported_at: DateTime<Utc>,
    pub entries: Vec<LexiconEntry>,
    pub associations: Vec<AssociationRule>,
}

impl LexiconExportBundle {
    pub fn new(entries: Vec<LexiconEntry>, associations: Vec<AssociationRule>) -> Self {
        Self {
            version: 1,
            exported_at: Utc::now(),
            entries,
            associations,
        }
    }
}

/// Platform-backed secret storage contract (e.g., Windows Credential Manager).
pub trait SecretStore: Send + Sync {
    fn get(&self, provider: ASRProviderKind, secondary: bool) -> Option<String>;
    fn set(&self, provider: ASRProviderKind, secondary: bool, value: &str) -> Result<(), String>;
    fn delete(&self, provider: ASRProviderKind, secondary: bool) -> Result<(), String>;
    fn has(&self, provider: ASRProviderKind, secondary: bool) -> bool {
        self.get(provider, secondary).is_some()
    }

    fn get_llm(&self, _preset_id: &str) -> Option<String> {
        None
    }
    fn set_llm(&self, _preset_id: &str, _value: &str) -> Result<(), String> {
        Err("LLM secret slot not supported".to_string())
    }
    fn delete_llm(&self, _preset_id: &str) -> Result<(), String> {
        Ok(())
    }
    fn has_llm(&self, preset_id: &str) -> bool {
        self.get_llm(preset_id).is_some()
    }
}

/// Pure in-memory secret store for session-only credentials and tests.
#[derive(Default)]
pub struct InMemorySecretStore {
    values: Mutex<HashMap<(ASRProviderKind, bool), String>>,
    llm_values: Mutex<HashMap<String, String>>,
}

impl InMemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for InMemorySecretStore {
    fn get(&self, provider: ASRProviderKind, secondary: bool) -> Option<String> {
        self.values
            .lock()
            .ok()
            .and_then(|map| map.get(&(provider, secondary)).cloned())
    }

    fn set(&self, provider: ASRProviderKind, secondary: bool, value: &str) -> Result<(), String> {
        let trimmed = value.trim();
        let mut map = self
            .values
            .lock()
            .map_err(|_| "secret store lock poisoned".to_string())?;
        if trimmed.is_empty() {
            map.remove(&(provider, secondary));
        } else {
            map.insert((provider, secondary), trimmed.to_string());
        }
        Ok(())
    }

    fn delete(&self, provider: ASRProviderKind, secondary: bool) -> Result<(), String> {
        let mut map = self
            .values
            .lock()
            .map_err(|_| "secret store lock poisoned".to_string())?;
        map.remove(&(provider, secondary));
        Ok(())
    }

    fn has(&self, provider: ASRProviderKind, secondary: bool) -> bool {
        self.values
            .lock()
            .map(|map| map.contains_key(&(provider, secondary)))
            .unwrap_or(false)
    }

    fn get_llm(&self, preset_id: &str) -> Option<String> {
        self.llm_values
            .lock()
            .ok()
            .and_then(|map| map.get(preset_id).cloned())
    }

    fn set_llm(&self, preset_id: &str, value: &str) -> Result<(), String> {
        let trimmed = value.trim();
        let mut map = self
            .llm_values
            .lock()
            .map_err(|_| "secret store lock poisoned".to_string())?;
        if trimmed.is_empty() {
            map.remove(preset_id);
        } else {
            map.insert(preset_id.to_string(), trimmed.to_string());
        }
        Ok(())
    }

    fn delete_llm(&self, preset_id: &str) -> Result<(), String> {
        let mut map = self
            .llm_values
            .lock()
            .map_err(|_| "secret store lock poisoned".to_string())?;
        map.remove(preset_id);
        Ok(())
    }

    fn has_llm(&self, preset_id: &str) -> bool {
        self.llm_values
            .lock()
            .map(|map| map.contains_key(preset_id))
            .unwrap_or(false)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedCloudCredentials {
    pub primary: Option<String>,
    pub secondary: Option<String>,
    pub has_primary: bool,
    pub has_secondary: bool,
    pub source_label: String,
    pub missing_hint: String,
}

impl Default for ResolvedCloudCredentials {
    fn default() -> Self {
        Self {
            primary: None,
            secondary: None,
            has_primary: false,
            has_secondary: false,
            source_label: ui_text("未配置"),
            missing_hint: ui_text("请在「识别与润色」中粘贴 API Key"),
        }
    }
}

impl ResolvedCloudCredentials {
    pub fn new(
        primary: Option<String>,
        secondary: Option<String>,
        has_primary: Option<bool>,
        has_secondary: Option<bool>,
        source_label: impl Into<String>,
        missing_hint: impl Into<String>,
    ) -> Self {
        let clean = |v: Option<String>| {
            v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        };
        let p = clean(primary);
        let s = clean(secondary);
        Self {
            has_primary: has_primary.unwrap_or(p.is_some()),
            has_secondary: has_secondary.unwrap_or(s.is_some()),
            primary: p,
            secondary: s,
            source_label: source_label.into(),
            missing_hint: missing_hint.into(),
        }
    }

    pub fn missing(missing_hint: impl Into<String>) -> Self {
        Self {
            missing_hint: missing_hint.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ASRResult {
    pub text: String,
    pub latency_ms: i64,
    pub engine_label: String,
    pub location: EngineLocation,
}

impl ASRResult {
    pub fn new(
        text: impl Into<String>,
        latency_ms: i64,
        engine_label: impl Into<String>,
        location: EngineLocation,
    ) -> Self {
        Self {
            text: text.into(),
            latency_ms,
            engine_label: engine_label.into(),
            location,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Error)]
pub enum ASRError {
    #[error("{}", ui_text("识别接口地址无效，请恢复默认接口或检查自定义地址"))]
    InvalidEndpoint(String),
    #[error("{}", ui_text_fmt("本地模式仅允许访问回环地址（127.0.0.1 / localhost），已拒绝：{0}", &[.0.as_str()]))]
    NonLoopbackLocalEndpoint(String),
    #[error("{}", ui_text_fmt("找不到音频文件：{0}", &[.0.as_str()]))]
    MissingAudioFile(String),
    #[error("{}", ui_text_fmt("音频文件过大（约 {0} MB，单次上限 {1} MB），请分段后再转写", &[&.0.to_string(), &.1.to_string()]))]
    AudioTooLarge(usize, usize),
    #[error("{}", ui_text("未检测到清晰语音，请靠近麦克风重试"))]
    EmptyTranscript,
    #[error("{}", ui_text("安全保护已生效：尚未开启向该在线服务发送音频的授权"))]
    ExternalUploadDisabled,
    #[error("{}", ui_text_fmt("未在环境变量中找到 API Key：{0}（本应用不保存明文密钥）", &[.0.as_str()]))]
    MissingAPIKeyEnv(String),
    #[error("{}", ui_text_fmt("尚未配置「{0}」的 API Key：{1}", &[.provider.as_str(), .hint.as_str()]))]
    MissingAPIKey { provider: String, hint: String },
    #[error("{}", ui_text_fmt("识别服务不可用：{0}", &[.0.as_str()]))]
    ServiceUnavailable(String),
    #[error("{}", ui_text_fmt("识别请求超时（超过 {0} 秒），录音已暂存可重试", &[&(*.0 as i64).to_string()]))]
    Timeout(f64),
    #[error("{}", ui_text_fmt("识别服务返回错误（状态 {0}）：{1}", &[&.0.to_string(), .1.as_str()]))]
    ServerError(i64, String),
    #[error("{}", ui_text("识别服务返回了无法解析的响应"))]
    InvalidResponse,
}

/// Endpoint security validator shared across local ASR, cloud ASR, and remote LLM clients.
pub struct EngineEndpoint;

impl EngineEndpoint {
    /// Returns `true` if `url`'s host is one of the literal loopback hosts
    /// (`127.0.0.1`, `localhost`, `::1`, `[::1]`).
    pub fn loopback(url: &Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        matches!(
            host.to_ascii_lowercase().as_str(),
            "127.0.0.1" | "localhost" | "::1" | "[::1]"
        )
    }

    /// Extracts the raw host portion before `url` crate canonicalization (e.g., to reject
    /// `http://2130706433`, `http://127.1`, `http://0x7f000001`, or `http://[0:0::1]`).
    fn raw_authority(raw: &str) -> Option<&str> {
        let (_, rest) = raw.trim().split_once("://")?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        Some(&rest[..end])
    }

    fn raw_host(raw: &str) -> Option<&str> {
        let auth = Self::raw_authority(raw)?;
        if auth.contains('@') {
            return None;
        }
        if auth.starts_with('[') {
            let close = auth.find(']')?;
            Some(&auth[..=close])
        } else {
            Some(auth.split(':').next().unwrap_or(auth))
        }
    }

    /// Returns `true` only if the raw URL string specifies a literal loopback host
    /// (`127.0.0.1`, `localhost`, `::1`, `[::1]`) with no userinfo.
    pub fn is_literal_loopback(raw: &str) -> bool {
        let Some(host) = Self::raw_host(raw) else {
            return false;
        };
        matches!(
            host.to_ascii_lowercase().as_str(),
            "127.0.0.1" | "localhost" | "::1" | "[::1]"
        )
    }

    /// Validates a parsed URL:
    /// - Rejects missing host and any userinfo (`user` / `password`).
    /// - Allows `http` or `https` only for literal loopback (`127.0.0.1`, `localhost`, `::1`, `[::1]`).
    /// - Rejects alternate localhost spellings (`localhost.`, `*.localhost`, `127.x.x.x`, `::ffff:127.x.x.x`).
    /// - Requires `https` for all non-loopback endpoints.
    pub fn allowed(url: &Url) -> bool {
        let Some(host_str) = url.host_str() else {
            return false;
        };
        if host_str.is_empty() || !url.username().is_empty() || url.password().is_some() {
            return false;
        }
        if Self::loopback(url) {
            return matches!(url.scheme(), "http" | "https");
        }
        let name = host_str
            .to_ascii_lowercase()
            .trim_matches(|c| c == '[' || c == ']' || c == '.')
            .to_string();
        if name.is_empty() || name == "localhost" || name.ends_with(".localhost") {
            return false;
        }
        match url.host() {
            Some(Host::Ipv4(v4)) => {
                if v4.is_loopback() {
                    return false;
                }
            }
            Some(Host::Ipv6(v6)) => {
                if v6.is_loopback() {
                    return false;
                }
                if v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()) {
                    return false;
                }
                #[allow(deprecated)]
                if v6.to_ipv4().is_some_and(|v4| v4.is_loopback()) {
                    return false;
                }
            }
            Some(Host::Domain(_)) => {}
            None => return false,
        }
        url.scheme() == "https"
    }

    /// Most apps ask for a base address such as `http://127.0.0.1:3425/v1`, so that is what people paste. Fills in the
    /// rest of the address that chat requests go to. An address with any other ending is used as it is.
    pub fn chat_completions(raw: &str) -> String {
        let raw = raw.trim();
        let base = raw.trim_end_matches('/');
        let Some((_, path)) = Url::parse(base).ok().filter(|u| u.has_host()).and_then(|_| base.split_once("://")) else {
            return raw.to_owned();
        };
        let Some((_, last)) = path.rsplit_once('/') else {
            return format!("{base}/v1/chat/completions");
        };
        let last = last.to_ascii_lowercase();
        let is_version = last.strip_prefix('v').is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
        if is_version || last == "openai" { format!("{base}/chat/completions") } else { raw.to_owned() }
    }

    /// Parses and validates a raw URL string, additionally rejecting empty `@` userinfo
    /// and non-literal loopback spellings that `url::Url` would otherwise canonicalize
    /// (such as `http://127.1`, `http://2130706433`, `http://0x7f000001`, `http://[0::1]`).
    pub fn parse_allowed(raw: &str) -> Option<Url> {
        let trimmed = raw.trim();
        let auth = Self::raw_authority(trimmed)?;
        if auth.contains('@') {
            return None;
        }
        let url = Url::parse(trimmed).ok()?;
        if Self::loopback(&url) && !Self::is_literal_loopback(trimmed) {
            return None;
        }
        if Self::allowed(&url) {
            Some(url)
        } else {
            None
        }
    }

    /// True for RFC1918 LAN IPs (10/8, 172.16/12, 192.168/16), Tailscale CGNAT (100.64/10),
    /// and mDNS `.local` hostnames — used on mobile to reach a home Mac/Windows local ASR server.
    pub fn private_lan(url: &Url) -> bool {
        let Some(host_str) = url.host_str() else {
            return false;
        };
        let name = host_str
            .to_ascii_lowercase()
            .trim_matches(|c| c == '[' || c == ']' || c == '.')
            .to_string();
        if name.ends_with(".local") && name != "local" {
            return true;
        }
        if let Some(Host::Ipv4(v4)) = url.host() {
            let [a, b, _, _] = v4.octets();
            if a == 10 {
                return true;
            }
            if a == 172 && (16..=31).contains(&b) {
                return true;
            }
            if a == 192 && b == 168 {
                return true;
            }
            if a == 100 && (64..=127).contains(&b) {
                return true;
            }
        }
        false
    }

    /// Mobile-friendly endpoint check: permits standard `allowed` plus HTTP on private LAN / Tailscale.
    pub fn allowed_for_mobile(url: &Url) -> bool {
        if Self::allowed(url) {
            return true;
        }
        if !url.username().is_empty() || url.password().is_some() {
            return false;
        }
        Self::private_lan(url) && matches!(url.scheme(), "http" | "https")
    }

    /// Same as [`parse_allowed`], plus rejects `?` and `#` on configured endpoint templates.
    pub fn parse_config_endpoint(raw: &str) -> Option<Url> {
        let trimmed = raw.trim();
        if trimmed.contains(['?', '#', '@']) {
            return None;
        }
        let url = Self::parse_allowed(trimmed)?;
        if url.query().is_some() || url.fragment().is_some() {
            return None;
        }
        Some(url)
    }

    pub fn is_valid_config_endpoint(raw: &str) -> bool {
        Self::parse_config_endpoint(raw).is_some()
    }
}

pub fn has_query_or_userinfo(endpoint: &str) -> bool {
    endpoint.contains(['?', '#', '@'])
}

/// Replaces all non-empty secrets (longest-first) with `[REDACTED]`, collapses whitespace,
/// and truncates to 240 Unicode scalar characters plus `…`.
pub fn redact_secrets(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    let mut sorted: Vec<&str> = secrets.iter().copied().filter(|s| !s.is_empty()).collect();
    sorted.sort_by(|a, b| b.len().cmp(&a.len()));
    for secret in sorted {
        out = out.replace(secret, "[REDACTED]");
    }
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= 240 {
        collapsed
    } else {
        let prefix: String = collapsed.chars().take(240).collect();
        format!("{prefix}…")
    }
}
