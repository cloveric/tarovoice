use std::collections::BTreeSet;
use std::sync::OnceLock;

use fancy_regex::Regex;

use crate::formatter::{applying_aliases, collect_alias_edits, ChineseFormatter};
use crate::i18n::ui_text;
use crate::models::{AppSettings, EditRisk, LexiconEntry, SceneMode};
use crate::pinyin::PinyinHelper;

const NEGATION_IDIOMS: &[&str] = &[
    "不然的话", "要不然", "不然", "不过", "可不可以", "要不要", "是不是", "能不能", "会不会",
    "好不好", "对不对", "行不行", "有没有", "不仅如此", "不仅", "不但", "不只", "不光",
    "不管", "不论", "不好意思", "不客气", "不错", "差不多吧", "差不多", "不可思议", "不可避免", "不可开交", "不得不",
    "不得了", "恨不得", "免不了", "不至于", "一不小心", "不妨", "不禁", "不时", "不像话",
    "脚不沾地", "迫不及待", "不亦乐乎", "爱不释手", "赞不绝口", "不胜感激", "不胜荣幸", "络绎不绝", "美不胜收", "目不暇接", "乐不可支", "毫不犹豫",
    "非得", "除非", "非但",
    "特别", "别的", "区别", "分别", "级别", "个别", "告别", "识别", "辨别", "差别", "性别", "类别",
    "未知", "无论", "无所谓", "无聊", "无缝", "无奈", "无敌", "无比", "无尽",
    "莫名", "莫非", "莫过于", "莫大", "莫测", "莫逆", "莫衷", "约莫", "莫斯科", "沙漠", "冷漠", "淡漠", "寂漠", "落漠", "漠视", "漠然",
];

fn compile_once<'a>(slot: &'a OnceLock<Regex>, pattern: &str) -> &'a Regex {
    slot.get_or_init(|| Regex::new(pattern).expect("valid static regex"))
}

fn push_unique_term(terms: &mut Vec<String>, seen: &mut BTreeSet<String>, term: &str, max_terms: usize) {
    let t = term.trim();
    if t.is_empty() || terms.len() >= max_terms {
        return;
    }
    if seen.insert(t.to_lowercase()) {
        terms.push(t.to_string());
    }
}

impl ChineseFormatter {
    pub(crate) fn is_kana(ch: char) -> bool {
        matches!(ch, '\u{3041}'..='\u{3096}' | '\u{30A1}'..='\u{30FA}' | '\u{FF66}'..='\u{FF9D}')
    }

    // Mirror Swift. Only strong script changes count, not individual names.
    pub(crate) fn language_review_note(input: &str, output: &str, instruction: &str) -> Option<String> {
        #[derive(Default)]
        struct Counts { han: usize, kana: usize, words: usize, letters: usize }
        fn counts(text: &str) -> Counts {
            let mut n = Counts::default();
            let mut run = 0;
            for ch in text.chars() {
                if ch.is_ascii_alphabetic() {
                    n.letters += 1;
                    run += 1;
                    if run == 2 { n.words += 1; }
                } else {
                    run = 0;
                    if ChineseFormatter::is_kana(ch) { n.kana += 1; }
                    if PinyinHelper::is_cjk_char(ch) { n.han += 1; }
                }
            }
            n
        }
        let a = counts(input);
        let b = counts(output);
        let added_cjk = b.han + b.kana >= a.han + a.kana + 2;
        let lost_english = (a.letters >= 6 && b.letters * 2 < a.letters && added_cjk)
            || (a.han + a.kana == 0 && a.letters >= 2 && b.letters == 0 && b.han + b.kana > 0);
        let lost_japanese = a.kana >= 3 && b.kana == 0 && (b.han >= 2 || b.words >= 1);
        let lost_chinese = a.han >= 2 && a.kana == 0
            && (b.kana >= 3
                || (b.words >= a.words + 2 && b.han * 2 < a.han)
                || (a.letters == 0 && b.han == 0 && b.letters >= 2)); // “好的” became “OK”
        if !(lost_english || lost_japanese || lost_chinese) || Self::requests_translation(instruction) {
            return None;
        }
        Some(ui_text("润色改变了原语种，已保留为候选"))
    }

    // Only inspect the custom setting, not instructions spoken in dictation.
    fn requests_translation(instruction: &str) -> bool {
        let rule = instruction.trim().chars().take(200).collect::<String>().to_lowercase().replace('’', "'");
        let preserve = ["不", "别", "別", "无需", "無需", "禁止", "勿", "do not", "don't", "never", "no translat",
                        "without translat", "しない", "しなく", "しません", "せず"];
        let translate = ["翻译", "翻譯", "译成", "译为", "譯成", "譯為", "译英", "译中", "译日",
                         "translate", "translation", "翻訳", "に訳", "英訳", "和訳"];
        rule.split(|ch: char| "，,。.!！?？;；\n".contains(ch)).any(|clause| {
            let has = |terms: &[&str]| terms.iter().any(|s| clause.contains(*s));
            if has(&preserve) { return false; }
            if has(&translate) { return true; }
            let specifies_output = has(&["输出", "輸出", "改成", "改为", "改為", "转成", "轉成"]);
            (specifies_output && has(&["中文", "英文", "日文", "汉语", "漢語", "英语", "英語", "日语", "日語", "日本語"]))
                || has(&["in english", "in chinese", "in japanese", "into english", "into chinese", "into japanese",
                    "用英文写", "用中文写", "用日文写", "用英文回复", "用中文回复", "用日文回复",
                         "英語で", "中国語で", "日本語で"])
        })
    }

    /// Counts non-whitespace, non-punctuation characters (Unicode letters & numbers).
    pub fn effective_char_count(text: &str) -> usize {
        text.chars()
            .filter(|c| c.is_alphabetic() || c.is_numeric())
            .count()
    }

    /// Runs only safe alias replacement and collects up to `max_terms` relevant lexicon entries.
    pub fn prepare_for_llm(
        raw_text: &str,
        entries: &[LexiconEntry],
        settings: &AppSettings,
        max_terms: usize,
    ) -> (String, Vec<String>) {
        Self::prepare_for_llm_for_scene(raw_text, entries, settings, SceneMode::General, max_terms)
    }

    /// Scene-aware variant that keeps ASCII case-only aliases unapplied in `Coding` mode.
    pub fn prepare_for_llm_for_scene(
        raw_text: &str,
        entries: &[LexiconEntry],
        settings: &AppSettings,
        scene: SceneMode,
        max_terms: usize,
    ) -> (String, Vec<String>) {
        Self::prepare_for_destination(raw_text, entries, settings, scene, max_terms, true)
    }

    pub fn prepare_for_destination(
        raw_text: &str,
        entries: &[LexiconEntry],
        settings: &AppSettings,
        scene: SceneMode,
        max_terms: usize,
        include_related_terms: bool,
    ) -> (String, Vec<String>) {
        let words = crate::common_words::CommonWords::shared();
        Self::prepare_with_words(raw_text, entries, settings, scene, max_terms, include_related_terms, words)
    }

    pub(crate) fn prepare_with_words(
        raw_text: &str,
        entries: &[LexiconEntry],
        settings: &AppSettings,
        scene: SceneMode,
        max_terms: usize,
        include_related_terms: bool,
        words: Option<&crate::common_words::CommonWords>,
    ) -> (String, Vec<String>) {
        let trimmed = raw_text.trim();
        if trimmed.is_empty() {
            return (String::new(), Vec::new());
        }

        let coding_mode = scene == SceneMode::Coding;
        let alias_plan = collect_alias_edits(trimmed, entries);
        let applied_aliases: Vec<_> = alias_plan
            .iter()
            .cloned()
            .map(|mut item| {
                let is_case_only_ascii = item.original.is_ascii()
                    && item.replacement.is_ascii()
                    && item.original.eq_ignore_ascii_case(&item.replacement);
                item.applied = !((item.risk == EditRisk::High
                    && !settings.auto_apply_high_risk_edits)
                    || (coding_mode && is_case_only_ascii));
                item
            })
            .chain(Self::sound_edits(trimmed, entries, settings, &alias_plan, words, &Default::default()))
            .collect();
        let prepared = applying_aliases(&applied_aliases, trimmed);

        let mut terms: Vec<String> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();

        if !include_related_terms {
            for edit in applied_aliases.iter().filter(|e| e.applied) {
                push_unique_term(&mut terms, &mut seen, &edit.replacement, max_terms);
            }
            for entry in entries.iter().filter(|e| e.enabled) {
                if terms.len() >= max_terms { break; }
                if entry.term.chars().count() >= 2 && prepared.contains(&entry.term) {
                    push_unique_term(&mut terms, &mut seen, &entry.term, max_terms);
                }
            }
            return (prepared, terms);
        }

        for edit in alias_plan.iter().chain(&applied_aliases) {
            push_unique_term(&mut terms, &mut seen, &edit.replacement, max_terms);
        }
        if terms.len() >= max_terms {
            return (prepared, terms);
        }

        let lower_raw = trimmed.to_lowercase();
        let lower_prep = prepared.to_lowercase();
        for entry in entries.iter().filter(|entry| entry.enabled) {
            if terms.len() >= max_terms {
                break;
            }
            let term = entry.term.trim();
            if term.chars().count() < 2 {
                continue;
            }
            let lt = term.to_lowercase();
            if lower_raw.contains(&lt) || lower_prep.contains(&lt) {
                push_unique_term(&mut terms, &mut seen, term, max_terms);
            }
        }
        if terms.len() >= max_terms {
            return (prepared, terms);
        }

        let text_sylls = PinyinHelper::analyze(&prepared).syllables;
        let joined_text = format!(" {} ", text_sylls.join(" "));
        let fuzzy_joined = if settings.enable_fuzzy_pinyin {
            let f: Vec<String> = text_sylls
                .iter()
                .map(|s| PinyinHelper::fuzzy_normalize(s))
                .collect();
            format!(" {} ", f.join(" "))
        } else {
            String::new()
        };

        for entry in entries.iter().filter(|entry| entry.enabled) {
            if terms.len() >= max_terms {
                break;
            }
            let term = entry.term.trim();
            if term.chars().count() < 2 || !term.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
                continue;
            }
            let fallback;
            let pinyin = if entry.pinyin.is_empty() {
                fallback = PinyinHelper::analyze(term).joined;
                &fallback
            } else { &entry.pinyin };
            let sylls: Vec<_> = pinyin.split_whitespace().collect();
            if sylls.len() < 2 {
                continue;
            }
            let needle = format!(" {} ", sylls.join(" "));
            if joined_text.contains(&needle) {
                push_unique_term(&mut terms, &mut seen, term, max_terms);
                continue;
            }
            if settings.enable_fuzzy_pinyin {
                let f: Vec<String> = sylls.iter().map(|s| PinyinHelper::fuzzy_normalize(s)).collect();
                let f_needle = format!(" {} ", f.join(" "));
                if fuzzy_joined.contains(&f_needle) {
                    push_unique_term(&mut terms, &mut seen, term, max_terms);
                }
            }
        }

        (prepared, terms)
    }

    /// Relaxed accuracy guard strictly for LLM rewrite outputs (default `Natural` intensity, no tone style).
    pub fn llm_rewrite_quality_note(original: &str, replacement: &str) -> Option<String> {
        Self::llm_rewrite_quality_note_with_options(
            original,
            replacement,
            crate::rewrite_presets::RewriteIntensity::Natural,
            crate::rewrite_presets::RewriteToneStyle::None,
        )
    }

    /// Relaxed accuracy guard parameterized by polish intensity (`Light` / `Natural` / `Concise`).
    pub fn llm_rewrite_quality_note_with_intensity(
        original: &str,
        replacement: &str,
        intensity: crate::rewrite_presets::RewriteIntensity,
    ) -> Option<String> {
        Self::llm_rewrite_quality_note_with_options(
            original,
            replacement,
            intensity,
            crate::rewrite_presets::RewriteToneStyle::None,
        )
    }

    /// Relaxed accuracy guard parameterized by both polish intensity and tone style.
    pub fn llm_rewrite_quality_note_with_options(
        original: &str,
        replacement: &str,
        intensity: crate::rewrite_presets::RewriteIntensity,
        tone_style: crate::rewrite_presets::RewriteToneStyle,
    ) -> Option<String> {
        use crate::rewrite_presets::{RewriteIntensity, RewriteToneStyle};
        let orig_trim = original.trim();
        let rep_trim = replacement.trim();
        if rep_trim.is_empty() {
            return Some(ui_text("润色结果为空"));
        }

        let orig_len = Self::effective_char_count(orig_trim);
        let rep_len = Self::effective_char_count(rep_trim);
        if rep_len == 0 {
            return Some(ui_text("润色结果为空"));
        }

        let is_expressive_tone = matches!(
            tone_style,
            RewriteToneStyle::Warm
                | RewriteToneStyle::Poetic
                | RewriteToneStyle::Romantic
                | RewriteToneStyle::Humorous
        );
        let analysis = analyze_original(orig_trim);
        let out = extract_clause_features_with_options(rep_trim, is_expressive_tone);
        let rep_has_marker = contains_self_correction_marker(rep_trim);
        let allowed = if rep_has_marker {
            &analysis.allowed_with_markers
        } else {
            &analysis.allowed_without_markers
        };
        let required = &analysis.required;

        let lower_base = if analysis.has_self_correction && analysis.required_effective_len > 0 {
            orig_len.min(analysis.required_effective_len)
        } else {
            orig_len
        };
        let mut min_ratio: f64 = match intensity {
            RewriteIntensity::Light => 0.55,
            RewriteIntensity::Natural => 0.28,
            RewriteIntensity::Concise => 0.10,
        };
        if tone_style == RewriteToneStyle::Cold {
            min_ratio = min_ratio.min(0.20);
        }
        if lower_base >= 10 {
            if (rep_len as f64) / (lower_base as f64) < min_ratio
                || (intensity == RewriteIntensity::Concise && lower_base >= 20 && rep_len < 3)
            {
                return Some(ui_text("字数变化过大，请核对是否遗漏或扩写"));
            }
        } else if lower_base > 0
            && (rep_len as f64) / (lower_base as f64)
                < (if intensity == RewriteIntensity::Concise || tone_style == RewriteToneStyle::Cold
                {
                    0.12
                } else {
                    0.2
                })
        {
            return Some(ui_text("字数变化过大，请核对是否遗漏或扩写"));
        }

        let max_ratio = if tone_style == RewriteToneStyle::None {
            1.25
        } else {
            2.20
        };
        let max_short_extra = if tone_style == RewriteToneStyle::None {
            8
        } else {
            24
        };
        if orig_len >= 10 {
            if (rep_len as f64) / (orig_len as f64) > max_ratio {
                return Some(ui_text("字数变化过大，请核对是否遗漏或扩写"));
            }
        } else if orig_len > 0 && rep_len > orig_len + max_short_extra {
            return Some(ui_text("字数变化过大，请核对是否遗漏或扩写"));
        }

        if intensity == RewriteIntensity::Concise {
            let active_allowed = if rep_has_marker {
                &analysis.allowed_with_markers
            } else {
                &analysis.active_allowed
            };
            if !out.negations.is_subset(&allowed.negations) {
                return Some(ui_text("涉及否定含义变化，请核对原意"));
            }
            for (clause_text, negs) in &analysis.active_negated_clauses {
                if shares_content_topic(clause_text, rep_trim) && !negs.is_subset(&out.negations) {
                    return Some(ui_text("涉及否定含义变化，请核对原意"));
                }
            }
            if !out.all_numbers().is_subset(&active_allowed.all_numbers()) {
                return Some(ui_text("涉及数字或时间变化，请核对原意"));
            }
            let allow_ord: BTreeSet<i64> = active_allowed
                .ordinals
                .union(&active_allowed.list_numbers)
                .copied()
                .collect();
            if !out.ordinals.is_subset(&allow_ord) {
                return Some(ui_text("涉及数字或时间变化，请核对原意"));
            }
            if !out
                .temporals
                .all_tagged()
                .is_subset(&active_allowed.temporals.all_tagged())
            {
                return Some(ui_text("涉及数字或时间变化，请核对原意"));
            }
            return None;
        }

        if !analysis.has_self_correction {
            static NEGATIVE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
            let re = NEGATIVE.get_or_init(|| regex::Regex::new(r"(?i)\b(?:not|never|no|cannot)\b|n['’]t\b|ないで|しない|ません|禁止").unwrap());
            if re.is_match(orig_trim) != re.is_match(rep_trim) {
                return Some(ui_text("涉及否定含义变化，请核对原意"));
            }
            fn clauses(s: &str) -> Vec<&str> {
                s.split(['，','。','！','？','；',';','!','?','\n']).map(str::trim).filter(|v| !v.is_empty()).collect()
            }
            let before = clauses(orig_trim);
            let after = clauses(rep_trim);
            if before.len() > 1 && before.len() == after.len() {
                for (old, new) in before.into_iter().zip(after) {
                    let x = extract_clause_features(old);
                    let y = extract_clause_features(new);
                    if !x.negations.is_empty() && y.negations.is_empty() {
                        return Some(ui_text("涉及否定含义变化，请核对原意"));
                    }
                    if (!x.all_numbers().is_empty() && !y.all_numbers().is_empty() && x.all_numbers().is_disjoint(&y.all_numbers()))
                        || (!x.temporals.weekdays.is_empty() && !y.temporals.weekdays.is_empty() && x.temporals.weekdays != y.temporals.weekdays) {
                        return Some(ui_text("涉及数字或时间变化，请核对原意"));
                    }
                }
            }
        }
        if !required.negations.is_subset(&out.negations)
            || !out.negations.is_subset(&allowed.negations)
        {
            return Some(ui_text("涉及否定含义变化，请核对原意"));
        }

        let req_nums = required.all_numbers();
        let out_nums = out.all_numbers();
        let mut out_nums_cover = out_nums.clone();
        if is_contiguous_enumeration(&out.list_numbers) {
            out_nums_cover.insert(out.list_numbers.len().to_string());
        }
        let allow_nums = allowed.all_numbers();
        if !req_nums.is_subset(&out_nums_cover) || !out_nums.is_subset(&allow_nums) {
            return Some(ui_text("涉及数字或时间变化，请核对原意"));
        }

        let mut req_ord = required.ordinals.clone();
        if is_contiguous_enumeration(&req_ord) {
            req_ord.clear();
        }
        let allow_ord: BTreeSet<i64> = allowed
            .ordinals
            .union(&allowed.list_numbers)
            .copied()
            .collect();
        let out_ord_cover: BTreeSet<i64> = out
            .ordinals
            .union(&out.list_numbers)
            .copied()
            .collect();
        if !req_ord.is_subset(&out_ord_cover) || !out.ordinals.is_subset(&allow_ord) {
            return Some(ui_text("涉及数字或时间变化，请核对原意"));
        }

        let mut req_temp = required.temporals.all_tagged();
        if tone_style != RewriteToneStyle::None {
            req_temp.remove("day:today");
        }
        let out_temp = out.temporals.all_tagged();
        let allow_temp = allowed.temporals.all_tagged();
        if !req_temp.is_subset(&out_temp) || !out_temp.is_subset(&allow_temp) {
            return Some(ui_text("涉及数字或时间变化，请核对原意"));
        }

        None
    }
}

#[derive(Default, Clone, PartialEq, Eq)]
struct TemporalFeatures {
    weekdays: BTreeSet<&'static str>,
    week_rels: BTreeSet<&'static str>,
    month_rels: BTreeSet<&'static str>,
    year_rels: BTreeSet<&'static str>,
    day_rels: BTreeSet<&'static str>,
    periods: BTreeSet<&'static str>,
}

impl TemporalFeatures {
    fn all_tagged(&self) -> BTreeSet<&'static str> {
        let mut out = BTreeSet::new();
        out.extend(self.weekdays.iter().copied());
        out.extend(self.week_rels.iter().copied());
        out.extend(self.month_rels.iter().copied());
        out.extend(self.year_rels.iter().copied());
        out.extend(self.day_rels.iter().copied());
        out.extend(self.periods.iter().copied());
        out
    }

    fn extend_from(&mut self, other: &Self) {
        self.weekdays.extend(other.weekdays.iter().copied());
        self.week_rels.extend(other.week_rels.iter().copied());
        self.month_rels.extend(other.month_rels.iter().copied());
        self.year_rels.extend(other.year_rels.iter().copied());
        self.day_rels.extend(other.day_rels.iter().copied());
        self.periods.extend(other.periods.iter().copied());
    }
}

#[derive(Default, Clone)]
struct ClauseFeatures {
    negations: BTreeSet<&'static str>,
    clock_numbers: BTreeSet<String>,
    other_numbers: BTreeSet<String>,
    ordinals: BTreeSet<i64>,
    list_numbers: BTreeSet<i64>,
    temporals: TemporalFeatures,
}

impl ClauseFeatures {
    fn all_numbers(&self) -> BTreeSet<String> {
        self.clock_numbers.union(&self.other_numbers).cloned().collect()
    }

    fn extend_from(&mut self, other: &Self) {
        self.negations.extend(other.negations.iter().copied());
        self.clock_numbers.extend(other.clock_numbers.iter().cloned());
        self.other_numbers.extend(other.other_numbers.iter().cloned());
        self.ordinals.extend(other.ordinals.iter().copied());
        self.list_numbers.extend(other.list_numbers.iter().copied());
        self.temporals.extend_from(&other.temporals);
    }
}

struct OriginalAnalysis {
    required: ClauseFeatures,
    active_allowed: ClauseFeatures,
    active_negated_clauses: Vec<(String, BTreeSet<&'static str>)>,
    allowed_without_markers: ClauseFeatures,
    allowed_with_markers: ClauseFeatures,
    has_self_correction: bool,
    required_effective_len: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CorrectionKind {
    BareGuide = 0,
    Weak = 1,
    Filler = 2,
    Strong = 3,
    SentenceReset = 4,
    FullReset = 5,
}

struct ClausePart {
    text: String,
    preceded_by_sentence_break: bool,
}

fn replace_all(slot: &OnceLock<Regex>, pattern: &str, text: &str, rep: &str) -> String {
    let re = compile_once(slot, pattern);
    re.try_replacen(text, 0, rep).map_or_else(|_| text.to_string(), |t| t.into_owned())
}

fn replace_matches_with(
    slot: &OnceLock<Regex>,
    pattern: &str,
    text: &str,
    mut transform: impl FnMut(&str) -> String,
) -> String {
    let re = compile_once(slot, pattern);
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in re.find_iter(text).map_while(Result::ok) {
        out.push_str(&text[last..m.start()]);
        out.push_str(&transform(m.as_str()));
        last = m.end();
    }
    out.push_str(&text[last..]);
    out
}

fn split_clauses_with_breaks(text: &str) -> Vec<ClausePart> {
    static SPLIT: OnceLock<Regex> = OnceLock::new();
    let re = compile_once(&SPLIT, r"[。！？!?；;，,\n]+");
    let mut out = Vec::new();
    let mut last = 0;
    let mut next_break = false;
    for m in re.find_iter(text).map_while(Result::ok) {
        let part = text[last..m.start()].trim();
        if !part.is_empty() {
            out.push(ClausePart {
                text: part.to_string(),
                preceded_by_sentence_break: next_break,
            });
            next_break = false;
        }
        if m.as_str()
            .chars()
            .any(|c| matches!(c, '。' | '！' | '？' | '!' | '?' | '\n'))
        {
            next_break = true;
        }
        last = m.end();
    }
    let tail = text[last..].trim();
    if !tail.is_empty() {
        out.push(ClausePart {
            text: tail.to_string(),
            preceded_by_sentence_break: next_break,
        });
    }
    out
}

fn shares_content_topic(clause: &str, output: &str) -> bool {
    static STRIP: OnceLock<Regex> = OnceLock::new();
    let stripped = replace_all(
        &STRIP,
        r"千万别|不可以|不需要|切勿|请勿|不要|尚未|从未|没有|不能|不可|无法|禁止|不用|不必|无需|无须|并非|不是|不会|别|勿|没|未|无|不|非|这个|那个|这些|那些|我们|你们|他们|大家|一下|一点|这里|那里",
        clause,
        " ",
    );
    let mut found_bigram = false;
    let mut singles = Vec::new();
    for run in stripped.split(|c: char| !('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        let chars: Vec<char> = run.chars().collect();
        if chars.len() >= 2 {
            found_bigram = true;
            for w in chars.windows(2) {
                let bg: String = w.iter().collect();
                if output.contains(&bg) {
                    return true;
                }
            }
        } else if chars.len() == 1 {
            singles.push(chars[0]);
        }
    }
    if !found_bigram {
        for ch in singles {
            if output.contains(ch) {
                return true;
            }
        }
    }
    false
}

fn first_match_end(slot: &OnceLock<Regex>, pattern: &str, text: &str) -> Option<usize> {
    let re = compile_once(slot, pattern);
    re.find(text).ok().flatten().filter(|m| m.start() == 0).map(|m| m.end())
}

fn detect_clause_marker(clause: &str) -> Option<(CorrectionKind, usize)> {
    static FULL_RESET: OnceLock<Regex> = OnceLock::new();
    static SENT_RESET: OnceLock<Regex> = OnceLock::new();
    static STRONG: OnceLock<Regex> = OnceLock::new();
    static FILLER: OnceLock<Regex> = OnceLock::new();
    static WEAK: OnceLock<Regex> = OnceLock::new();
    static BARE: OnceLock<Regex> = OnceLock::new();
    if let Some(end) = first_match_end(
        &FULL_RESET,
        r"^(?:[哦嗯啊呃哎诶噢唉呀]+)?(?:(?:不对|不是)[，,、\s]*)?(?:(?:前面|刚才)(?:的|那段|那些|说的)?都?不算了?|算了[，,、\s]*我?(?:重说|重新说)(?:一下|一遍)?|我?(?:重说|重新说)(?:一下|一遍)?)(?=$|[\s，,。！？!?：:]|其实|应该|我是说|我的意思是|改到|改成|改为|换成|(?:[今明后上下本这][天周月年]|周[一二三四五六日天]|星期|\d|[一二两三四五六七八九十]+点))[\s，,。！？!?：:]*",
        clause,
    ) {
        return Some((CorrectionKind::FullReset, end));
    }
    if let Some(end) = first_match_end(
        &SENT_RESET,
        r"^(?:[哦嗯啊呃哎诶噢唉呀]+)?(?:(?:不对|不是)[，,、\s]*)?(?:不是这样(?:子|的啦|的|啊|呀|吧)?)(?=$|[\s，,。！？!?：:]|其实|应该|我是说|我的意思是|改到|改成|改为|换成|(?:[今明后上下本这][天周月年]|周[一二三四五六日天]|星期|\d|[一二两三四五六七八九十]+点))[\s，,。！？!?：:]*",
        clause,
    ) {
        return Some((CorrectionKind::SentenceReset, end));
    }
    if let Some(end) = first_match_end(
        &STRONG,
        r"^(?:不对不对|口误|说错了(?=$|[\s，,。！？!?：:]))[\s，,。！？!?：:]*",
        clause,
    ) {
        return Some((CorrectionKind::Strong, end));
    }
    if let Some(end) = first_match_end(
        &FILLER,
        r"^[哦嗯啊呃哎诶噢唉呀]+(?:不是|不对|不)(?=$|[\s，,。！？!?：:]|改到|改成|改为|换成|是)[\s，,。！？!?：:]*",
        clause,
    ) {
        return Some((CorrectionKind::Filler, end));
    }
    if let Some(end) = first_match_end(
        &WEAK,
        r"^(?:不对|不是|算了)(?=$|[\s，,。！？!?：:]|改到|改成|改为|换成|应该|其实|我|是)[\s，,。！？!?：:]*",
        clause,
    ) {
        return Some((CorrectionKind::Weak, end));
    }
    if first_match_end(&BARE, r"^(?:改到|改成|改为|换成)", clause).is_some() {
        return Some((CorrectionKind::BareGuide, 0));
    }
    None
}

fn action_head(clause: &str) -> String {
    static LEAD: OnceLock<Regex> = OnceLock::new();
    let stripped = replace_all(
        &LEAD,
        r"^(?:我们|大家|麻烦|帮我|请先|请|先|把|再|也|都|就|直接|还是|那|然后)+",
        clause,
        "",
    );
    let chars: String = stripped
        .trim()
        .chars()
        .filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c))
        .take(2)
        .collect();
    if chars.chars().count() == 2 { chars } else { String::new() }
}

fn overlap_score(prior: &ClauseFeatures, repl: &ClauseFeatures) -> i32 {
    let mut score = 0;
    if !repl.clock_numbers.is_empty() && !prior.clock_numbers.is_empty() { score += 10; }
    if !repl.temporals.weekdays.is_empty() && !prior.temporals.weekdays.is_empty() { score += 8; }
    if !repl.temporals.day_rels.is_empty()
        && (!prior.temporals.day_rels.is_empty() || !prior.temporals.weekdays.is_empty())
    {
        score += 8;
    }
    if !repl.temporals.week_rels.is_empty() && !prior.temporals.week_rels.is_empty() { score += 6; }
    if !repl.temporals.month_rels.is_empty() && !prior.temporals.month_rels.is_empty() { score += 6; }
    if !repl.temporals.year_rels.is_empty() && !prior.temporals.year_rels.is_empty() { score += 6; }
    if !repl.temporals.periods.is_empty() && !prior.temporals.periods.is_empty() { score += 5; }
    if !repl.ordinals.is_empty() && !prior.ordinals.is_empty() { score += 4; }
    if !repl.other_numbers.is_empty() && !prior.other_numbers.is_empty() { score += 4; }
    score
}

fn contains_self_correction_marker(text: &str) -> bool {
    let clauses = split_clauses_with_breaks(text);
    for part in clauses.iter().skip(1) {
        if let Some((kind, _)) = detect_clause_marker(&part.text) {
            if kind >= CorrectionKind::Weak {
                return true;
            }
        }
    }
    false
}

fn analyze_original(text: &str) -> OriginalAnalysis {
    static REPL_GUIDE: OnceLock<Regex> = OnceLock::new();
    let parts = split_clauses_with_breaks(text);
    let clauses: Vec<String> = parts.iter().map(|p| p.text.clone()).collect();
    let allowed_with = extract_clause_features(text);
    if clauses.len() <= 1 {
        let active_negated_clauses = if allowed_with.negations.is_empty() {
            Vec::new()
        } else {
            vec![(text.to_string(), allowed_with.negations.clone())]
        };
        return OriginalAnalysis {
            required: allowed_with.clone(),
            active_allowed: allowed_with.clone(),
            active_negated_clauses,
            allowed_without_markers: allowed_with.clone(),
            allowed_with_markers: allowed_with,
            has_self_correction: false,
            required_effective_len: ChineseFormatter::effective_char_count(text),
        };
    }

    let mut clause_texts = clauses.clone();
    let mut clause_feats: Vec<ClauseFeatures> = clauses.iter().map(|c| extract_clause_features(c)).collect();
    let mut active = vec![true; clauses.len()];
    let mut stripped_for_allowed = clauses.clone();
    let mut consumed_as_repl = vec![false; clauses.len()];
    let mut has_correction = false;
    let mut inherited_temporals = TemporalFeatures::default();
    let mut reset_allowed_temporals = TemporalFeatures::default();

    let inherit_unchanged_temporals =
        |prior: &TemporalFeatures, repl: &TemporalFeatures, target: &mut TemporalFeatures| {
            let repl_has_full_day = !repl.day_rels.is_empty();
            let repl_has_weekday = !repl.weekdays.is_empty();
            if !repl_has_full_day && !repl_has_weekday {
                target.day_rels.extend(prior.day_rels.iter().copied());
                target.weekdays.extend(prior.weekdays.iter().copied());
            }
            if !repl_has_full_day && repl.week_rels.is_empty() {
                target.week_rels.extend(prior.week_rels.iter().copied());
            }
            if repl.month_rels.is_empty() {
                target.month_rels.extend(prior.month_rels.iter().copied());
            }
            if repl.year_rels.is_empty() {
                target.year_rels.extend(prior.year_rels.iter().copied());
            }
            if repl.periods.is_empty() {
                target.periods.extend(prior.periods.iter().copied());
            }
        };

    for i in 1..clauses.len() {
        if consumed_as_repl[i] {
            continue;
        }
        let Some((initial_kind, initial_end)) = detect_clause_marker(&clauses[i]) else {
            continue;
        };

        // Resolve chained consecutive marker clauses (e.g. "不对不对，不是这样，改到四点半")
        let mut effective_kind = initial_kind;
        let mut chain_indices: Vec<usize> = Vec::new();
        let repl_text: String;
        let repl_idx: Option<usize>;
        let final_marker_idx: usize;
        let final_marker_end: usize;
        let final_rem: String;
        let uses_next: bool;

        let mut cur_idx = i;
        let mut cur_end = initial_end;
        loop {
            let rem = if cur_end > 0 {
                clauses[cur_idx][cur_end..].trim().to_string()
            } else {
                clauses[cur_idx].clone()
            };
            if cur_end > 0 && rem.is_empty() {
                chain_indices.push(cur_idx);
                let next_idx = cur_idx + 1;
                if next_idx < clauses.len() {
                    if let Some((next_kind, next_end)) = detect_clause_marker(&clauses[next_idx]) {
                        if next_end > 0 {
                            if next_kind > effective_kind {
                                effective_kind = next_kind;
                            }
                            cur_idx = next_idx;
                            cur_end = next_end;
                            continue;
                        }
                    }
                    uses_next = true;
                    repl_text = clauses[next_idx].clone();
                    repl_idx = Some(next_idx);
                    final_marker_idx = cur_idx;
                    final_marker_end = cur_end;
                    final_rem = String::new();
                    break;
                } else {
                    uses_next = true;
                    repl_text = String::new();
                    repl_idx = None;
                    final_marker_idx = cur_idx;
                    final_marker_end = cur_end;
                    final_rem = String::new();
                    break;
                }
            } else {
                uses_next = false;
                final_marker_idx = cur_idx;
                final_marker_end = cur_end;
                final_rem = rem.clone();
                repl_text = rem;
                repl_idx = Some(cur_idx);
                break;
            }
        }

        let mut recent = Vec::new();
        let mut j = i;
        while j > 0 && recent.len() < 3 {
            j -= 1;
            if active[j] && !clause_texts[j].is_empty() {
                recent.push(j);
            }
        }
        if recent.is_empty() {
            continue;
        }

        let repl_feat = extract_clause_features(&repl_text);
        let repl_head = action_head(&repl_text);
        let has_guide = !repl_text.is_empty()
            && first_match_end(
                &REPL_GUIDE,
                r"^(?:改到|改成|改为|换成|应该是|其实是|我是说|我的意思是|是说|是(?=[这那明后今上下周月年\d一二两三四五六七八九十]))",
                &repl_text,
            )
            .is_some();

        let mut best_overlap_idx = None;
        let mut best_score = 0;
        for &idx in &recent {
            let sc = overlap_score(&clause_feats[idx], &repl_feat);
            if sc > best_score {
                best_score = sc;
                best_overlap_idx = Some(idx);
            }
        }
        let prefix_match_idx = if !repl_head.is_empty() {
            recent.iter().copied().find(|&idx| action_head(&clause_texts[idx]) == repl_head)
        } else {
            None
        };

        let should_trigger = match effective_kind {
            CorrectionKind::FullReset | CorrectionKind::SentenceReset => !repl_text.is_empty(),
            CorrectionKind::Strong | CorrectionKind::Filler => true,
            CorrectionKind::Weak => {
                !repl_text.is_empty() && (has_guide || best_overlap_idx.is_some() || prefix_match_idx.is_some())
            }
            CorrectionKind::BareGuide => best_overlap_idx.is_some(),
        };
        if !should_trigger {
            if effective_kind == CorrectionKind::Weak && uses_next && repl_idx.is_some() {
                has_correction = true;
                for &m in &chain_indices {
                    stripped_for_allowed[m].clear();
                    clause_texts[m].clear();
                    active[m] = false;
                    if m != i {
                        consumed_as_repl[m] = true;
                    }
                }
            }
            continue;
        }

        has_correction = true;
        for &m in &chain_indices {
            stripped_for_allowed[m].clear();
            clause_texts[m].clear();
            clause_feats[m] = ClauseFeatures::default();
            active[m] = false;
            if m != i {
                consumed_as_repl[m] = true;
            }
        }
        if final_marker_end > 0 && !final_rem.is_empty() {
            stripped_for_allowed[final_marker_idx] = final_rem.clone();
            clause_feats[final_marker_idx] = extract_clause_features(&final_rem);
            clause_texts[final_marker_idx] = final_rem;
            if final_marker_idx != i {
                consumed_as_repl[final_marker_idx] = true;
            }
        }
        if let Some(r_idx) = repl_idx {
            if r_idx != i {
                consumed_as_repl[r_idx] = true;
            }
        }

        if effective_kind == CorrectionKind::FullReset {
            let mut retracted_temps = inherited_temporals.clone();
            for k in 0..i {
                if active[k] {
                    retracted_temps.extend_from(&clause_feats[k].temporals);
                    active[k] = false;
                }
            }
            inherited_temporals = TemporalFeatures::default();
            reset_allowed_temporals = TemporalFeatures::default();
            inherit_unchanged_temporals(
                &retracted_temps,
                &repl_feat.temporals,
                &mut reset_allowed_temporals,
            );
            continue;
        }
        if effective_kind == CorrectionKind::SentenceReset {
            let mut sentence_start = i - 1;
            while sentence_start > 0 && !parts[sentence_start].preceded_by_sentence_break {
                sentence_start -= 1;
            }
            let mut retracted_temps = if sentence_start == 0 {
                inherited_temporals.clone()
            } else {
                TemporalFeatures::default()
            };
            for k in sentence_start..i {
                if active[k] {
                    retracted_temps.extend_from(&clause_feats[k].temporals);
                    active[k] = false;
                }
            }
            if sentence_start == 0 {
                inherited_temporals = TemporalFeatures::default();
            }
            inherit_unchanged_temporals(
                &retracted_temps,
                &repl_feat.temporals,
                &mut reset_allowed_temporals,
            );
            continue;
        }

        let target_idx = best_overlap_idx.or(prefix_match_idx).unwrap_or(recent[0]);
        let prior_feat = clause_feats[target_idx].clone();

        inherit_unchanged_temporals(
            &prior_feat.temporals,
            &repl_feat.temporals,
            &mut inherited_temporals,
        );

        let clock_only_swap = !repl_feat.clock_numbers.is_empty()
            && !prior_feat.clock_numbers.is_empty()
            && repl_feat.other_numbers.is_empty()
            && repl_feat.ordinals.is_empty()
            && !prior_feat.other_numbers.is_empty();
        if clock_only_swap {
            clause_feats[target_idx] = ClauseFeatures {
                negations: prior_feat.negations,
                clock_numbers: BTreeSet::new(),
                other_numbers: prior_feat.other_numbers,
                ordinals: prior_feat.ordinals,
                list_numbers: BTreeSet::new(),
                temporals: TemporalFeatures::default(),
            };
            active[target_idx] = true;
            clause_texts[target_idx].clear();
        } else {
            active[target_idx] = false;
        }
    }

    if !has_correction {
        let mut active_negated_clauses = Vec::new();
        for idx in 0..clauses.len() {
            if !clause_feats[idx].negations.is_empty() {
                active_negated_clauses
                    .push((clause_texts[idx].clone(), clause_feats[idx].negations.clone()));
            }
        }
        return OriginalAnalysis {
            required: allowed_with.clone(),
            active_allowed: allowed_with.clone(),
            active_negated_clauses,
            allowed_without_markers: allowed_with.clone(),
            allowed_with_markers: allowed_with,
            has_self_correction: false,
            required_effective_len: ChineseFormatter::effective_char_count(text),
        };
    }

    let mut required = ClauseFeatures::default();
    let mut active_negated_clauses = Vec::new();
    let mut req_len = 0;
    for i in 0..clauses.len() {
        if active[i] {
            required.extend_from(&clause_feats[i]);
            req_len += ChineseFormatter::effective_char_count(&clause_texts[i]);
            if !clause_feats[i].negations.is_empty() && !clause_texts[i].is_empty() {
                active_negated_clauses
                    .push((clause_texts[i].clone(), clause_feats[i].negations.clone()));
            }
        }
    }
    required.temporals.extend_from(&inherited_temporals);
    let mut active_allowed = required.clone();
    active_allowed.temporals.extend_from(&reset_allowed_temporals);

    let allowed_without_text = stripped_for_allowed
        .iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("，");
    let mut allowed_without = extract_clause_features(&allowed_without_text);
    allowed_without.temporals.extend_from(&inherited_temporals);
    allowed_without
        .temporals
        .extend_from(&reset_allowed_temporals);
    OriginalAnalysis {
        active_allowed,
        required,
        active_negated_clauses,
        allowed_without_markers: allowed_without,
        allowed_with_markers: allowed_with,
        has_self_correction: true,
        required_effective_len: req_len,
    }
}

fn is_contiguous_enumeration(ordinals: &BTreeSet<i64>) -> bool {
    if ordinals.len() < 2 {
        return false;
    }
    (1..=(ordinals.len() as i64)).all(|n| ordinals.contains(&n))
}

fn extract_clause_features(text: &str) -> ClauseFeatures {
    extract_clause_features_with_options(text, false)
}

fn extract_clause_features_with_options(text: &str, strip_literary_yi: bool) -> ClauseFeatures {
    let negations = extract_negation_categories(text);
    let (after_temp, temporals) = extract_temporals_and_strip(text);
    let (after_ord, ordinals, list_numbers) = extract_ordinals_and_strip(&after_temp);
    let (clock_numbers, other_numbers) =
        extract_normalized_number_sets(&after_ord, strip_literary_yi);
    ClauseFeatures {
        negations,
        clock_numbers,
        other_numbers,
        ordinals,
        list_numbers,
        temporals,
    }
}

fn weekday_tag(ch: char) -> Option<&'static str> {
    match ch {
        '一' | '1' => Some("wd:1"),
        '二' | '2' => Some("wd:2"),
        '三' | '3' => Some("wd:3"),
        '四' | '4' => Some("wd:4"),
        '五' | '5' => Some("wd:5"),
        '六' | '6' => Some("wd:6"),
        '日' | '天' | '7' => Some("wd:7"),
        _ => None,
    }
}

fn extract_temporals_and_strip(text: &str) -> (String, TemporalFeatures) {
    static C1: OnceLock<Regex> = OnceLock::new();
    static C2: OnceLock<Regex> = OnceLock::new();
    static C3: OnceLock<Regex> = OnceLock::new();
    static C4: OnceLock<Regex> = OnceLock::new();
    static C5: OnceLock<Regex> = OnceLock::new();
    static C6: OnceLock<Regex> = OnceLock::new();
    static WD_THIS: OnceLock<Regex> = OnceLock::new();
    static WD_PREV: OnceLock<Regex> = OnceLock::new();
    static WD_NEXT: OnceLock<Regex> = OnceLock::new();
    static WD_BARE: OnceLock<Regex> = OnceLock::new();
    static W_P2: OnceLock<Regex> = OnceLock::new();
    static W_N2: OnceLock<Regex> = OnceLock::new();
    static W_P1: OnceLock<Regex> = OnceLock::new();
    static W_N1: OnceLock<Regex> = OnceLock::new();
    static W_T: OnceLock<Regex> = OnceLock::new();
    static M_P2: OnceLock<Regex> = OnceLock::new();
    static M_N2: OnceLock<Regex> = OnceLock::new();
    static M_P1: OnceLock<Regex> = OnceLock::new();
    static M_N1: OnceLock<Regex> = OnceLock::new();
    static M_T: OnceLock<Regex> = OnceLock::new();
    static Y_P3: OnceLock<Regex> = OnceLock::new();
    static Y_P2: OnceLock<Regex> = OnceLock::new();
    static Y_P1: OnceLock<Regex> = OnceLock::new();
    static Y_T: OnceLock<Regex> = OnceLock::new();
    static Y_N1: OnceLock<Regex> = OnceLock::new();
    static Y_N3: OnceLock<Regex> = OnceLock::new();
    static Y_N2: OnceLock<Regex> = OnceLock::new();
    static D_P3: OnceLock<Regex> = OnceLock::new();
    static D_P2: OnceLock<Regex> = OnceLock::new();
    static D_P1: OnceLock<Regex> = OnceLock::new();
    static D_T: OnceLock<Regex> = OnceLock::new();
    static D_N1: OnceLock<Regex> = OnceLock::new();
    static D_N3: OnceLock<Regex> = OnceLock::new();
    static D_N2: OnceLock<Regex> = OnceLock::new();
    static P_DAWN: OnceLock<Regex> = OnceLock::new();
    static P_MORN: OnceLock<Regex> = OnceLock::new();
    static P_NOON: OnceLock<Regex> = OnceLock::new();
    static P_AFT: OnceLock<Regex> = OnceLock::new();
    static P_EVE: OnceLock<Regex> = OnceLock::new();

    let mut s = text.to_string();
    let mut t = TemporalFeatures::default();

    let compounds: [(&OnceLock<Regex>, &str, &str, &str); 6] = [
        (&C1, r"昨天晚上|昨晚|昨夜|昨宵", "day:prev", "period:evening"),
        (&C2, r"今天晚上|今晚|今夜|今宵|今夕", "day:today", "period:evening"),
        (&C3, r"明天晚上|明晚|明夜|明宵", "day:next", "period:evening"),
        (&C4, r"昨天早上|昨早", "day:prev", "period:morning"),
        (&C5, r"今天早上|今早|今晨", "day:today", "period:morning"),
        (&C6, r"明天早上|明早|明晨", "day:next", "period:morning"),
    ];
    for (slot, pat, day_tag, per_tag) in compounds {
        s = replace_matches_with(slot, pat, &s, |_| {
            t.day_rels.insert(day_tag);
            t.periods.insert(per_tag);
            " ".to_string()
        });
    }

    s = replace_matches_with(
        &WD_THIS,
        r"(?:这个?|本)(?:星期|礼拜|周)(?:[一1](?!(?:共|起|直|度|般|些|样|边|次|遍|回|趟|个|点|下(?!午)))|[二三四五六日天234567](?!(?:次|遍|回|趟|个|点)))",
        &s,
        |raw| {
            if let Some(tag) = raw.chars().last().and_then(weekday_tag) {
                t.weekdays.insert(tag);
            }
            " ".to_string()
        },
    );
    s = replace_matches_with(
        &WD_PREV,
        r"上上?个?(?:星期|礼拜|周)(?:[一1](?!(?:共|起|直|度|般|些|样|边|次|遍|回|趟|个|点|下(?!午)))|[二三四五六日天234567](?!(?:次|遍|回|趟|个|点)))",
        &s,
        |raw| {
            if let Some(tag) = raw.chars().last().and_then(weekday_tag) {
                t.week_rels.insert(if raw.starts_with("上上") { "week:prev2" } else { "week:prev" });
                t.weekdays.insert(tag);
            }
            " ".to_string()
        },
    );
    s = replace_matches_with(
        &WD_NEXT,
        r"下下?个?(?:星期|礼拜|周)(?:[一1](?!(?:共|起|直|度|般|些|样|边|次|遍|回|趟|个|点|下(?!午)))|[二三四五六日天234567](?!(?:次|遍|回|趟|个|点)))",
        &s,
        |raw| {
            if let Some(tag) = raw.chars().last().and_then(weekday_tag) {
                t.week_rels.insert(if raw.starts_with("下下") { "week:next2" } else { "week:next" });
                t.weekdays.insert(tag);
            }
            " ".to_string()
        },
    );
    s = replace_matches_with(
        &WD_BARE,
        r"(?:星期|礼拜|周)(?:[一1](?!(?:共|起|直|度|般|些|样|边|次|遍|回|趟|个|点|下(?!午)))|[二三四五六日天234567](?!(?:次|遍|回|趟|个|点)))",
        &s,
        |raw| {
            if let Some(tag) = raw.chars().last().and_then(weekday_tag) {
                t.weekdays.insert(tag);
            }
            " ".to_string()
        },
    );

    for (slot, pat, tag) in [
        (&W_P2, r"上上个?(?:周|星期|礼拜)", "week:prev2"),
        (&W_N2, r"下下个?(?:周|星期|礼拜)", "week:next2"),
        (&W_P1, r"上个?(?:周|星期|礼拜)", "week:prev"),
        (&W_N1, r"下个?(?:周|星期|礼拜)", "week:next"),
        (&W_T, r"(?:这个?|本)(?:周|星期|礼拜)", "week:this"),
    ] {
        s = replace_matches_with(slot, pat, &s, |_| { t.week_rels.insert(tag); " ".to_string() });
    }
    for (slot, pat, tag) in [
        (&M_P2, r"上上个?月", "month:prev2"),
        (&M_N2, r"下下个?月", "month:next2"),
        (&M_P1, r"上个?月", "month:prev"),
        (&M_N1, r"下个?月", "month:next"),
        (&M_T, r"(?:这个?|本)月", "month:this"),
    ] {
        s = replace_matches_with(slot, pat, &s, |_| { t.month_rels.insert(tag); " ".to_string() });
    }
    for (slot, pat, tag) in [
        (&Y_P3, "大前年", "year:prev3"),
        (&Y_P2, "前年", "year:prev2"),
        (&Y_P1, "去年", "year:prev"),
        (&Y_T, "今年", "year:this"),
        (&Y_N1, "明年", "year:next"),
        (&Y_N3, "大后年", "year:next3"),
        (&Y_N2, "后年", "year:next2"),
    ] {
        s = replace_matches_with(slot, pat, &s, |_| { t.year_rels.insert(tag); " ".to_string() });
    }
    for (slot, pat, tag) in [
        (&D_P3, "大前天", "day:prev3"),
        (&D_P2, "前天", "day:prev2"),
        (&D_P1, "昨天|昨日", "day:prev"),
        (&D_T, "今天|今日|今儿", "day:today"),
        (&D_N1, "明天|明日", "day:next"),
        (&D_N3, "大后天", "day:next3"),
        (&D_N2, "后天", "day:next2"),
    ] {
        s = replace_matches_with(slot, pat, &s, |_| { t.day_rels.insert(tag); " ".to_string() });
    }
    for (slot, pat, tag) in [
        (&P_DAWN, "凌晨|半夜|深夜", "period:dawn"),
        (&P_MORN, "早上|早晨|上午|清晨|一早|早间", "period:morning"),
        (&P_NOON, "中午|正午|午间", "period:noon"),
        (&P_AFT, "下午|午后", "period:afternoon"),
        (&P_EVE, "晚上|晚间|夜里|夜晚|夜间|傍晚|暮色|夜色|入夜|薄暮|向晚|日暮", "period:evening"),
    ] {
        s = replace_matches_with(slot, pat, &s, |_| { t.periods.insert(tag); " ".to_string() });
    }

    (s, t)
}

fn parse_small_int(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(v) = trimmed.parse::<i64>() {
        return Some(v);
    }
    parse_relaxed_chinese_int(trimmed)
}

fn extract_ordinals_and_strip(text: &str) -> (String, BTreeSet<i64>, BTreeSet<i64>) {
    static IDIOMS: OnceLock<Regex> = OnceLock::new();
    static PAREN: OnceLock<Regex> = OnceLock::new();
    static NUM_LIST: OnceLock<Regex> = OnceLock::new();
    static ZH_DUN: OnceLock<Regex> = OnceLock::new();
    static ZH_SHI: OnceLock<Regex> = OnceLock::new();
    static DI_LIST: OnceLock<Regex> = OnceLock::new();
    static DI_ORD: OnceLock<Regex> = OnceLock::new();

    let mut s = replace_all(&IDIOMS, r"第一时间|第一手|第一反应|第一次|第二天|第三方", text, " ");
    let mut ordinals = BTreeSet::new();
    let mut list_nums = BTreeSet::new();

    s = replace_matches_with(
        &PAREN,
        r"(?<![A-Za-z0-9])[（(]\s*(?:\d{1,2}|[一二三四五六七八九十])\s*[）)]",
        &s,
        |raw| {
            let inner = raw.trim_matches(|c| matches!(c, '(' | ')' | '（' | '）' | ' '));
            if let Some(v) = parse_small_int(inner).filter(|&v| v >= 1) {
                list_nums.insert(v);
            }
            " ".to_string()
        },
    );
    s = replace_matches_with(
        &NUM_LIST,
        r"(?m)(?:^|[。！？!?\n；;：:])\s*\d{1,2}\s*(?:\.(?!\d)|[、)）])\s*",
        &s,
        |raw| {
            let lead = raw.chars().next().filter(|&c| "。！？!?\n；;：:".contains(c)).map(|c| c.to_string()).unwrap_or_default();
            let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
            if let Ok(v) = digits.parse::<i64>() {
                if v >= 1 { list_nums.insert(v); }
            }
            format!("{lead} ")
        },
    );
    s = replace_matches_with(
        &ZH_DUN,
        r"(?m)(?:^|[。！？!?\n；;：:])\s*[一二三四五六七八九十]\s*、(?!\s*[一二三四五六七八九十]\s*[、，,组排])",
        &s,
        |raw| {
            let lead = raw.chars().next().filter(|&c| "。！？!?\n；;：:".contains(c)).map(|c| c.to_string()).unwrap_or_default();
            let zh: String = raw.chars().filter(|&c| "一二三四五六七八九十".contains(c)).collect();
            if let Some(v) = parse_small_int(&zh).filter(|&v| v >= 1) {
                list_nums.insert(v);
            }
            format!("{lead} ")
        },
    );
    s = replace_matches_with(
        &ZH_SHI,
        r"(?m)(?:^|[。！？!?\n；;，,：:])\s*[一二三四五六七八九十]\s*是(?![一二三四五六七八九十])",
        &s,
        |raw| {
            let lead = raw.chars().next().filter(|&c| "。！？!?\n；;，,：:".contains(c)).map(|c| c.to_string()).unwrap_or_default();
            let zh: String = raw.chars().filter(|&c| "一二三四五六七八九十".contains(c)).collect();
            if let Some(v) = parse_small_int(&zh).filter(|&v| v >= 1) {
                list_nums.insert(v);
            }
            format!("{lead} ")
        },
    );
    s = replace_matches_with(
        &DI_LIST,
        r"(?m)(?:^|[。！？!?\n；;，,：:])\s*第\s*(?:\d{1,2}|[一二三四五六七八九十]+)\s*(?:是|点|[，,、：:\s])",
        &s,
        |raw| {
            let lead = raw.chars().next().filter(|&c| "。！？!?\n；;，,：:".contains(c)).map(|c| c.to_string()).unwrap_or_default();
            let num_part: String = raw.chars().filter(|&c| c.is_ascii_digit() || "一二三四五六七八九十".contains(c)).collect();
            if let Some(v) = parse_small_int(&num_part).filter(|&v| v >= 1) {
                list_nums.insert(v);
            }
            format!("{lead} ")
        },
    );
    s = replace_matches_with(
        &DI_ORD,
        r"第\s*(?:\d+|[一二三四五六七八九十百]+)(?!\s*季度)",
        &s,
        |raw| {
            let num_part: String = raw.chars().filter(|&c| c.is_ascii_digit() || "一二三四五六七八九十百".contains(c)).collect();
            if let Some(v) = parse_small_int(&num_part).filter(|&v| v >= 1) {
                ordinals.insert(v);
            }
            " ".to_string()
        },
    );

    (s, ordinals, list_nums)
}

fn extract_negation_categories(text: &str) -> BTreeSet<&'static str> {
    static LEADING_BUSHI: OnceLock<Regex> = OnceLock::new();
    static BOUNDED_NON_NEG: OnceLock<Regex> = OnceLock::new();
    static NEG_TOKENS: OnceLock<Regex> = OnceLock::new();

    let mut s = replace_all(
        &LEADING_BUSHI,
        r"(?:^|[。！？!?\n；;，,])\s*不是(?:[，,、：:\s]|说)",
        text,
        " ",
    );
    for idiom in NEGATION_IDIOMS {
        s = s.replace(idiom, " ");
    }
    s = replace_all(
        &BOUNDED_NON_NEG,
        r"(?<!并)非常|别人(?!工)|(?<!并)未来(?!得及|过)|无线(?!索)|无疑(?!问)|无限(?!制)|无数(?!据)",
        &s,
        " ",
    );

    let re = compile_once(
        &NEG_TOKENS,
        r"千万别|不可以|不需要|不可行|切勿|请勿|切莫|不要|不许|不准|不得|避免|杜绝|尚未|从未|没有|不能|不可|无法|禁止|不用|不必|无需|无须|并非|不是|不会|别|勿|莫|没|未|无|不|非",
    );
    let mut cats = BTreeSet::new();
    for m in re.find_iter(&s).map_while(Result::ok) {
        let cat = match m.as_str() {
            "不要" | "千万别" | "别" | "勿" | "切勿" | "请勿" | "切莫" | "莫" | "不许" | "不准" | "不得" | "避免" | "杜绝" => "prohibit",
            "没有" | "没" | "未" | "尚未" | "从未" | "无" => "absent",
            "不能" | "不可" | "不可以" | "无法" | "禁止" => "forbid",
            "不用" | "不必" | "无需" | "无须" | "不需要" => "unneeded",
            _ => "negate",
        };
        cats.insert(cat);
    }
    cats
}

fn add_clock_token(raw: &str, clocks: &mut BTreeSet<String>) {
    if let Some(v) = parse_small_int(raw) {
        clocks.insert(v.to_string());
    }
}

fn strip_clock_pattern(
    slot: &OnceLock<Regex>,
    pattern: &str,
    text: &str,
    mut handle: impl FnMut(&fancy_regex::Captures<'_>),
) -> String {
    let re = compile_once(slot, pattern);
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in re.captures_iter(text).map_while(Result::ok) {
        if let Some(m) = caps.get(0) {
            handle(&caps);
            out.push_str(&text[last..m.start()]);
            out.push(' ');
            last = m.end();
        }
    }
    out.push_str(&text[last..]);
    out
}

fn extract_normalized_number_sets(
    text: &str,
    strip_literary_yi: bool,
) -> (BTreeSet<String>, BTreeSet<String>) {
    static YI_IDIOMS: OnceLock<Regex> = OnceLock::new();
    static LITERARY_YI: OnceLock<Regex> = OnceLock::new();
    static YI_GE: OnceLock<Regex> = OnceLock::new();
    static YOU_YIDIAN: OnceLock<Regex> = OnceLock::new();
    static NUM_IDIOMS: OnceLock<Regex> = OnceLock::new();
    static CONV_DAY: OnceLock<Regex> = OnceLock::new();
    static COMP_YIDIAN: OnceLock<Regex> = OnceLock::new();
    static CLOCK_00: OnceLock<Regex> = OnceLock::new();
    static CLOCK_HHMM: OnceLock<Regex> = OnceLock::new();
    static DIAN_YIKE: OnceLock<Regex> = OnceLock::new();
    static DIAN_SANKE: OnceLock<Regex> = OnceLock::new();
    static DIAN_BAN: OnceLock<Regex> = OnceLock::new();
    static DIAN_FEN: OnceLock<Regex> = OnceLock::new();
    static DIAN_SHI: OnceLock<Regex> = OnceLock::new();
    static DIAN_BARE: OnceLock<Regex> = OnceLock::new();
    static LITERARY_SHI: OnceLock<Regex> = OnceLock::new();
    static PERCENT_ZH: OnceLock<Regex> = OnceLock::new();
    static ZH_DOT: OnceLock<Regex> = OnceLock::new();
    static TOKENS: OnceLock<Regex> = OnceLock::new();

    let mut clocks = BTreeSet::new();
    let mut s = replace_all(
        &YI_IDIOMS,
        r"(?<![0-9零〇一二两三四五六七八九十百千万亿])一(?:不小心|方面|会儿|会|下子|下|些|般|直|起|同|样|边|点儿|共|定|致|旦|切|遍|件事|想到|看到|听到|说起|提起)|(?<![0-9零〇一二两三四五六七八九十百千万亿点])一(?:种|位|处|版|次)",
        text,
        " ",
    );
    if strip_literary_yi {
        s = replace_all(
            &LITERARY_YI,
            r"(?<![0-9零〇一二两三四五六七八九十百千万亿月年点第])(?:一(?:抹|缕|丝|盏|弯|袭|纸|腔|隅|瞬|念|叶|卷|泓|汪|庭|窗|帘|枕|阕|脉|川|尘|生|世|如|往|帧|瓯|壶|炉|席|桌|觉|顿)|一份(?:心意|温暖|温柔|思念|牵挂|欢喜|浪漫|默契|问候|祝福|宁静|从容|惬意|安稳|甜蜜)|一(?:场|段)(?:梦|雨|雪|风|花事|烟火|旅途|时光|岁月|清欢|好梦|温柔|缘分|邂逅)|一日(?:疲惫|忙碌|奔波|喧嚣|清欢|安好|欢喜|温柔|辛劳|风尘)|一夜(?:星河|月色|微风|烟火|相思|良辰|好梦|安眠|清欢))",
            &s,
            " ",
        );
    }
    s = replace_all(
        &YI_GE,
        r"(?<![0-9零〇一二两三四五六七八九十百千万亿点])一个(?![月年天小时分钟秒块元万亿])",
        &s,
        " ",
    );
    s = replace_all(
        &YOU_YIDIAN,
        r"有一点(?![0-9零〇一二三四五六七八九十百千万亿半钟分])",
        &s,
        " ",
    );
    s = replace_all(
        &NUM_IDIOMS,
        r"(?<![0-9零〇一二两三四五六七八九十百千万亿点])(?:另一方面|千方百计|千万|万千|万一|万分|十足|百忙|一再|再三|一时|一度|一律|一概|一向|一贯|一味|一举|一目|一齐|一并|一早|一连|一通|一番|一阵)|(?<![0-9零〇一二两三四五六七八九十百千万亿点])十分(?!钟|之)",
        &s,
        " ",
    );
    s = replace_all(&CONV_DAY, r"一整[天日]|(?:忙(?:碌)?|累|折腾|奔波|辛苦|劳碌)了?一[天日]", &s, " ");
    s = replace_all(&COMP_YIDIAN, r"[好快慢多少小大早晚轻重长短高低远近]一点", &s, " ");

    s = strip_clock_pattern(&CLOCK_00, r"(?<!:)\b(\d{1,2}):00\b(?!:)", &s, |c| {
        if let Some(m) = c.get(1) { add_clock_token(m.as_str(), &mut clocks); }
    });
    s = strip_clock_pattern(&CLOCK_HHMM, r"(?<!:)\b(\d{1,2}):([0-5]\d)\b(?!:)", &s, |c| {
        if let Some(m) = c.get(1) { add_clock_token(m.as_str(), &mut clocks); }
        if let Some(m) = c.get(2) { add_clock_token(m.as_str(), &mut clocks); }
    });
    s = strip_clock_pattern(&DIAN_YIKE, r"([0-9零〇一二两三四五六七八九十]+)\s*点\s*一刻", &s, |c| {
        if let Some(m) = c.get(1) { add_clock_token(m.as_str(), &mut clocks); }
        clocks.insert("15".to_string());
    });
    s = strip_clock_pattern(&DIAN_SANKE, r"([0-9零〇一二两三四五六七八九十]+)\s*点\s*三刻", &s, |c| {
        if let Some(m) = c.get(1) { add_clock_token(m.as_str(), &mut clocks); }
        clocks.insert("45".to_string());
    });
    s = strip_clock_pattern(&DIAN_BAN, r"([0-9零〇一二两三四五六七八九十]+)\s*点\s*半", &s, |c| {
        if let Some(m) = c.get(1) { add_clock_token(m.as_str(), &mut clocks); }
        clocks.insert("30".to_string());
    });
    s = strip_clock_pattern(
        &DIAN_FEN,
        r"([0-9零〇一二两三四五六七八九十]+)\s*点\s*([零〇][一二三四五六七八九]|[二三四五]?十[一二三四五六七八九]?|[0-5][0-9])\s*分(?!之|钟)",
        &s,
        |c| {
            if let Some(m) = c.get(1) { add_clock_token(m.as_str(), &mut clocks); }
            if let Some(m) = c.get(2) { add_clock_token(m.as_str(), &mut clocks); }
        },
    );
    s = strip_clock_pattern(
        &DIAN_SHI,
        r"([零〇一二两三四五六七八九十]+)点([二三四五]十[一二三四五六七八九]?|十[一二三四五六七八九]?)(?!点)",
        &s,
        |c| {
            if let Some(m) = c.get(1) { add_clock_token(m.as_str(), &mut clocks); }
            if let Some(m) = c.get(2) { add_clock_token(m.as_str(), &mut clocks); }
        },
    );
    s = strip_clock_pattern(
        &DIAN_BARE,
        r"(?<![这那看有说提0-9零〇一二两三四五六七八九十百千万亿点])([0-9]{1,2}|[零〇一二两三四五六七八九十]{1,3})\s*点(?:\s*[钟整])?(?![0-9零〇一二三四五六七八九十百千万点儿])",
        &s,
        |c| {
            if let Some(m) = c.get(1) {
                if let Some(v) = parse_small_int(m.as_str()) {
                    clocks.insert(v.to_string());
                }
            }
        },
    );
    s = strip_clock_pattern(
        &LITERARY_SHI,
        r"(?<![0-9零〇一二两三四五六七八九十百千万亿点小])([零〇一二两三四五六七八九十]{1,3})\s*时(?![代间候光机刻长差效速])",
        &s,
        |c| {
            if let Some(m) = c.get(1) {
                if let Some(v) = parse_small_int(m.as_str()) {
                    if (1..=24).contains(&v) {
                        clocks.insert(v.to_string());
                    }
                }
            }
        },
    );

    s = replace_all(
        &PERCENT_ZH,
        r"百分之([0-9]+(?:\.[0-9]+)?|[零〇一二两三四五六七八九十百千万]+(?:点[零〇一二三四五六七八九]+)?)",
        &s,
        "$1%",
    );

    let converted = replace_matches_with(
        &ZH_DOT,
        r"[零〇一二两三四五六七八九十百千万]+(?:点[零〇一二两三四五六七八九]+)+",
        &s,
        |raw| {
            let parts: Vec<&str> = raw.split('点').collect();
            let mut out_parts = Vec::with_capacity(parts.len());
            for (idx, part) in parts.iter().enumerate() {
                if idx == 0 {
                    if let Some(v) = parse_relaxed_chinese_int(part) {
                        out_parts.push(v.to_string());
                    } else {
                        return raw.to_string();
                    }
                } else if let Some(digits) = parse_chinese_digit_run(part) {
                    out_parts.push(digits);
                } else {
                    return raw.to_string();
                }
            }
            out_parts.join(".")
        },
    );

    let tok_re = compile_once(
        &TOKENS,
        r"(?<![A-Za-z0-9])(-?\d+(?:\.\d+){2,})|((?:(?<![A-Za-z0-9])-)?\d+(?:\.\d+)?)\s*([十百千万亿]?)(%?)|(?:一半|半个|半天|半小时|半年|半月|半分钟|(?<![\u{4E00}-\u{9FFF}])半)|([零〇一二两三四五六七八九十百千万亿]+)(%?)",
    );
    let mut result = BTreeSet::new();
    for caps in tok_re.captures_iter(&converted).map_while(Result::ok) {
        if let Some(ver) = caps.get(1) {
            result.insert(ver.as_str().to_string());
        } else if let Some(num_m) = caps.get(2) {
            let unit = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let pct = caps.get(4).map(|m| m.as_str()).unwrap_or("");
            if let Ok(base) = num_m.as_str().parse::<f64>() {
                let mult = match unit {
                    "十" => 10.0,
                    "百" => 100.0,
                    "千" => 1_000.0,
                    "万" => 10_000.0,
                    "亿" => 100_000_000.0,
                    _ => 1.0,
                };
                result.insert(format!("{}{pct}", format_canonical_number(base * mult)));
            }
        } else if let Some(zh_m) = caps.get(5) {
            let pct = caps.get(6).map(|m| m.as_str()).unwrap_or("");
            if let Some(val) = parse_relaxed_chinese_int(zh_m.as_str()) {
                result.insert(format!("{val}{pct}"));
            }
        } else {
            result.insert("0.5".to_string());
        }
    }
    (clocks, result)
}

fn format_canonical_number(value: f64) -> String {
    if value.round() == value && value.abs() < 1e15 {
        if value == 0.0 {
            return "0".to_string();
        }
        return (value as i64).to_string();
    }
    let mut s = format!("{value:.6}");
    while s.contains('.') && (s.ends_with('0') || s.ends_with('.')) {
        s.pop();
    }
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

fn chinese_digit(ch: char) -> Option<i64> {
    match ch {
        '零' | '〇' => Some(0),
        '一' => Some(1),
        '二' | '两' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    }
}

fn parse_chinese_digit_run(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        out.push_str(&chinese_digit(ch)?.to_string());
    }
    Some(out)
}

fn parse_relaxed_chinese_int(s: &str) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    let mut total: i64 = 0;
    let mut section: i64 = 0;
    let mut number: i64 = 0;
    let mut has_digit = false;
    let mut has_unit = false;
    let mut last_unit: i64 = 0;
    let mut saw_zero_since_last_unit = false;
    for ch in s.chars() {
        if let Some(d) = chinese_digit(ch) {
            if has_digit && !has_unit {
                return parse_chinese_digit_run(s)?.parse::<i64>().ok();
            }
            if d == 0 && has_unit {
                saw_zero_since_last_unit = true;
                has_digit = false;
                number = 0;
            } else {
                number = d;
                has_digit = true;
            }
        } else {
            match ch {
                '十' => {
                    section = section.checked_add((if has_digit { number } else { 1 }) * 10)?;
                    number = 0;
                    has_digit = false;
                    has_unit = true;
                    last_unit = 10;
                    saw_zero_since_last_unit = false;
                }
                '百' => {
                    section = section.checked_add((if has_digit { number } else { 1 }) * 100)?;
                    number = 0;
                    has_digit = false;
                    has_unit = true;
                    last_unit = 100;
                    saw_zero_since_last_unit = false;
                }
                '千' => {
                    section = section.checked_add((if has_digit { number } else { 1 }) * 1_000)?;
                    number = 0;
                    has_digit = false;
                    has_unit = true;
                    last_unit = 1_000;
                    saw_zero_since_last_unit = false;
                }
                '万' => {
                    let add = if has_digit {
                        number
                    } else if section == 0 {
                        1
                    } else {
                        0
                    };
                    section = section.checked_add(add)?;
                    total = total.checked_add(section.checked_mul(10_000)?)?;
                    section = 0;
                    number = 0;
                    has_digit = false;
                    has_unit = true;
                    last_unit = 10_000;
                    saw_zero_since_last_unit = false;
                }
                '亿' => {
                    let add = if has_digit {
                        number
                    } else if section == 0 && total == 0 {
                        1
                    } else {
                        0
                    };
                    section = section.checked_add(add)?;
                    total = total.checked_add(section)?.checked_mul(100_000_000)?;
                    section = 0;
                    number = 0;
                    has_digit = false;
                    has_unit = true;
                    last_unit = 100_000_000;
                    saw_zero_since_last_unit = false;
                }
                _ => return None,
            }
        }
    }
    if has_digit {
        let tail = if !saw_zero_since_last_unit && last_unit >= 100 && number > 0 && number < 10 {
            number.checked_mul(last_unit / 10)?
        } else {
            number
        };
        section = section.checked_add(tail)?;
    }
    let value = total.checked_add(section)?;
    if value == 0 && !s.contains('零') && !s.contains('〇') {
        return None;
    }
    Some(value)
}
