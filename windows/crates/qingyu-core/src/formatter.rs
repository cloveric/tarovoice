use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::common_words::CommonWords;
use crate::dictation_action::DictationAction;
use crate::diff::{DiffSegment, TextDiff};
use crate::i18n::{ui_text, ui_text_fmt};
use crate::models::{
    AppSettings, AppliedReplacement, AssociationItem, AssociationRule, AssociationSource,
    CandidateItem, CandidateStyle, CorrectionHint, CorrectionReason, EditKind, EditRisk,
    HistoryRecord, LexiconCategory, LexiconEntry, PunctuationStyle, SceneMode, TextEditItem,
};
use crate::sound_alike::SoundHint;
use crate::word_pack::WordPack;
use crate::pinyin::{MatchQuality, PinyinHelper};

#[derive(Clone, Debug, PartialEq)]
pub struct FormatOutput {
    pub primary_text: String,
    pub primary_style: CandidateStyle,
    pub candidates: Vec<CandidateItem>,
    pub edits: Vec<TextEditItem>,
    pub diff_segments: Vec<DiffSegment>,
    pub applied_replacements: Vec<AppliedReplacement>,
    pub corrections: Vec<CorrectionHint>,
    pub recommended_index: usize,
}

pub const NEGATION_TOKENS: &[&str] = &[
    "不可以", "不要", "不能", "不会", "不可", "不是", "不对", "没有", "从未", "无需", "不用",
    "并非", "禁止", "取消", "拒绝", "无法", "无须", "无", "切勿", "请勿", "别", "没", "未", "非",
    "不", "勿",
];

pub(crate) const PERSON_TITLES: &[&str] = &[
    "老师", "经理", "主任", "总监", "博士", "教授", "先生", "女士", "小姐", "同学", "医生",
    "大夫", "律师", "队长", "局长", "总", "工", "哥", "姐", "叔", "姨",
];

const PERSON_INTRODUCERS: &str = "找问给跟和让请由叫向对帮同约";

const COMMON_SURNAMES_STR: &str = concat!(
    "赵钱孙李周吴郑王冯陈褚卫蒋沈韩杨朱秦尤许何吕施张孔曹严华金魏陶姜",
    "谢邹喻柏水窦章云苏潘葛奚范彭郎鲁韦昌马苗凤花方俞任袁柳唐罗薛伍余",
    "顾孟平黄和穆萧尹姚邵湛汪祁毛狄米贝明臧计成戴宋庞熊纪舒屈项祝董梁",
    "杜阮蓝闵席季麻强贾路娄危江童颜郭梅盛林刁钟徐邱骆高夏蔡田樊胡凌霍",
    "虞万支柯管卢莫房裘缪干解应宗丁宣邓郁单杭洪包诸左石崔吉龚程嵇邢滑",
    "裴陆荣翁荀羊惠甄曲家封芮储靳汲邴糜松井段富巫乌焦巴弓牧隗山谷车侯",
    "全班仰秋仲伊宫宁仇栾暴甘钭厉戎祖武符刘景詹束龙叶幸司韶郜黎蓟薄印",
    "宿白怀蒲邰从鄂索咸籍赖卓蔺屠蒙池乔阴郁胥能苍双闻莘党翟谭贡劳逄姬",
    "申扶堵冉宰郦雍郤璩桑桂濮牛寿通边扈燕冀郏浦尚农温别庄晏柴瞿阎充慕",
    "连茹习宦艾鱼容向古易慎戈廖庾终暨居衡步都耿满弘匡国文寇广禄阙东欧"
);

fn protected_common_words() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "然后", "因为", "所以", "我们", "你们", "他们", "可以", "这个", "那个", "这些",
            "那些", "进行", "已经", "没有", "需要", "希望", "可能", "就是", "还是", "但是",
            "如果", "时候", "之前", "之后", "自己", "现在", "应该", "什么", "怎么", "一下",
            "一个", "一些", "问题", "工作", "时间", "大家", "觉得", "比较", "非常", "开始",
            "结束", "这样", "那样", "这里", "那里", "而且", "或者", "虽然", "不过", "其实",
            "大概", "基本", "目前", "今天", "明天", "昨天", "上午", "下午", "晚上", "直接",
            "完全", "自动", "本地", "系统", "中文", "不是", "不对", "不要", "不能", "不会",
            "不用", "无需", "禁止", "取消", "拒绝", "并非", "第一", "第二", "第三", "第四",
            "第五", "首先", "其次", "最后", "以上", "以下",
        ]
        .into_iter()
        .collect()
    })
}

pub(crate) fn common_surnames() -> &'static HashSet<char> {
    static SET: OnceLock<HashSet<char>> = OnceLock::new();
    SET.get_or_init(|| COMMON_SURNAMES_STR.chars().collect())
}

fn number_sig_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"[+−-]?[¥$€£]?\d+(?:[.,:]\d+)*%?|[零一二三四五六七八九十百千万亿两半]+")
            .expect("valid number regex")
    })
}

fn negation_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(&NEGATION_TOKENS.join("|")).expect("valid negation regex"))
}

fn protected_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = [
            r"`{3}[\s\S]*?`{3}|`[^`]*`",
            r#"“[^”]*”|「[^」]*」|『[^』]*』|"[^"\n]*""#,
            r"https?://[^\s，。！？；：、)」”]+",
            r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}",
            r"(?:[~.]?/|[A-Za-z]:\\)[\p{L}0-9._~:/\\-]+",
            r"\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?",
            r"[A-Za-z0-9]+_[A-Za-z0-9_]+",
        ]
        .join("|");
        Regex::new(&format!("(?i){pattern}")).expect("valid protected regex")
    })
}

fn spoken_number_regex() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        let integer = "[零〇一二两三四五六七八九十百千万]{1,10}";
        let fraction = "[零〇一二三四五六七八九]{1,8}";
        let pattern = format!(
            "(?:百分之({integer})|端口({integer})|(?<![零〇一二两三四五六七八九十百千万亿点])({integer})点({fraction})版本)(?![零〇一二两三四五六七八九十百千万亿点])"
        );
        FancyRegex::new(&pattern).expect("valid spoken number regex")
    })
}

fn filler_regexes() -> &'static [(Regex, EditRisk, &'static str)] {
    static RE: OnceLock<Vec<(Regex, EditRisk, &'static str)>> = OnceLock::new();
    RE.get_or_init(|| {
        vec![
            (
                Regex::new(r"^(?:嗯+|啊+|呃+|额+|哦+)[，,、\s]+").unwrap(),
                EditRisk::Low,
                "去除句首语气词",
            ),
            (
                Regex::new(r"^(?:那个|这个嘛|就是说|怎么说呢|然后就是|其实吧|反正就是)[，,][，,、\s]*")
                    .unwrap(),
                EditRisk::Medium,
                "去除句首口水词",
            ),
            (
                Regex::new(r"([。！？!?；;\n]\s*)(?:嗯+|啊+|呃+|额+)[，,、\s]+").unwrap(),
                EditRisk::Low,
                "去除句首语气词",
            ),
            (
                Regex::new(r"([，,]\s*)(?:嗯+|啊+|呃+|额+|那个|就是说|怎么说呢)[，,]+").unwrap(),
                EditRisk::Medium,
                "去除句中独立口水词",
            ),
        ]
    })
}

fn self_correction_clause_regex() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        FancyRegex::new(
            r"(?:^|(?<=[。！？!?；;\n]))([^。！？!?；;\n]{4,60}?)[，,。；;\s]+(?:不对|哦不对|说错了|重说|不是)[，,、\s]*(?:是|应该是|应该|改成|换成|我是说)\s*([^。！？!?；;\n]{4,})",
        )
        .expect("valid self correction clause regex")
    })
}

fn self_correction_time_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"([^。！？!?；;\n]*?)([0-9一二两三四五六七八九十]+点(?:半|[0-9一二三四五六七八九十分]*)?)([^，,。！？!?；;\n]{0,8}?)[，,。；;\s]*(?:不对|哦不对|说错了|不是)[，,、\s]*(?:是|改成|应该是)\s*([0-9一二两三四五六七八九十]+点(?:半|[0-9一二三四五六七八九十分]*)?)",
        )
        .expect("valid self correction time regex")
    })
}

fn punct_non_coding_regexes() -> &'static [(FancyRegex, &'static str)] {
    static RE: OnceLock<Vec<(FancyRegex, &'static str)>> = OnceLock::new();
    RE.get_or_init(|| {
        vec![
            (FancyRegex::new(r"(?<=[\p{Han}]),[^\S\r\n]*").unwrap(), "，"),
            (FancyRegex::new(r"(?<=[\p{Han}])\?").unwrap(), "？"),
            (FancyRegex::new(r"(?<=[\p{Han}])!").unwrap(), "！"),
            (FancyRegex::new(r"(?<=[\p{Han}]);").unwrap(), "；"),
            (FancyRegex::new(r"(?<=[\p{Han}]):(?!//)").unwrap(), "："),
        ]
    })
}

fn punct_cleanup_regexes() -> &'static [(FancyRegex, &'static str)] {
    static RE: OnceLock<Vec<(FancyRegex, &'static str)>> = OnceLock::new();
    RE.get_or_init(|| {
        vec![
            (FancyRegex::new(r"[，,]{2,}").unwrap(), "，"),
            (FancyRegex::new(r"。{2,}").unwrap(), "。"),
            (FancyRegex::new(r"，。").unwrap(), "。"),
            (FancyRegex::new(r"。，").unwrap(), "。"),
            (FancyRegex::new(r"！。").unwrap(), "！"),
            (FancyRegex::new(r"？。").unwrap(), "？"),
            (FancyRegex::new(r"\s+([，。！？；：、])").unwrap(), "$1"),
            (
                FancyRegex::new(r"([，。！？；：、]) +(?=[\p{Han}])").unwrap(),
                "$1",
            ),
        ]
    })
}

fn cjk_spacing_regexes() -> &'static [(Regex, &'static str)] {
    static RE: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    RE.get_or_init(|| {
        vec![
            (Regex::new(r"([\p{Han}])([A-Za-z0-9])").unwrap(), "$1 $2"),
            (Regex::new(r"([A-Za-z0-9%+#])([\p{Han}])").unwrap(), "$1 $2"),
        ]
    })
}

fn ws_spaces_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\S)[ \t]{2,}").unwrap()) // not the indentation
}

fn ws_newlines_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\n{3,}").unwrap())
}

fn ordinal_regexes() -> &'static [Vec<(&'static str, FancyRegex)>] {
    static RE: OnceLock<Vec<Vec<(&'static str, FancyRegex)>>> = OnceLock::new();
    RE.get_or_init(|| {
        let groups: &[&[&str]] = &[
            &["第一", "第二", "第三", "第四", "第五", "第六", "第七", "第八", "第九", "第十"],
            &["首先", "其次", "最后"],
        ];
        groups
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|&m| {
                        let escaped = regex::escape(m);
                        let pat = format!(r"(?:^|(?<=[。！？!?；;，,：:\s])){escaped}[，,、：:\s]+");
                        (m, FancyRegex::new(&pat).expect("valid ordinal regex"))
                    })
                    .collect()
            })
            .collect()
    })
}

fn all_ordinals_regex() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        FancyRegex::new(r"(?:^|(?<=[。！？!?；;，,：:\s]))(?:第[一二三四五六七八九十]+|首先|其次|再次|最后)[，,、：:\s]+").unwrap()
    })
}

fn closing_remark_regex() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| FancyRegex::new(r"(?<=[。！？!?])\s*以上(?:就是|是|这些|几点)").unwrap())
}

/// “the cursor” and “to type less” are plain English, not the products.
fn is_plain_english(alias: &str, before: &str) -> bool {
    let words: &[&str] = match alias.to_lowercase().as_str() {
        "cursor" => &["the", "a", "your", "my", "this", "that", "mouse", "text", "blinking"],
        "type less" => {
            &["to", "can", "will", "could", "should", "must", "you", "we", "they", "and", "or", "not", "just"]
        }
        _ => return false,
    };
    let before = before.trim_end_matches(' ');
    let start = before.rfind(|c: char| !c.is_ascii_alphabetic()).map_or(0, |i| {
        i + before[i..].chars().next().map_or(0, char::len_utf8)
    });
    words.contains(&before[start..].to_lowercase().as_str())
}

pub struct ChineseFormatter;

impl ChineseFormatter {
    // MARK: - Safety Inspection Helpers

    pub fn contains_negation(text: &str) -> bool {
        NEGATION_TOKENS.iter().any(|tok| text.contains(tok))
    }

    pub fn extract_number_signatures(text: &str) -> Vec<String> {
        let mut cleaned = text.to_string();
        for idiom in ["千问", "一下", "一样", "一般", "一起", "一直", "一定"] {
            if cleaned.contains(idiom) {
                cleaned = cleaned.replace(idiom, "");
            }
        }
        number_sig_regex()
            .find_iter(&cleaned)
            .map(|m| m.as_str().to_string())
            .collect()
    }

    /// Returns a human-readable protection warning if replacing `original` with `replacement`
    /// modifies, drops, or adds numbers or negation words.
    pub fn number_or_negation_risk(original: &str, replacement: &str) -> Option<String> {
        let neg_re = negation_regex();
        let neg_a: Vec<&str> = neg_re.find_iter(original).map(|m| m.as_str()).collect();
        let neg_b: Vec<&str> = neg_re.find_iter(replacement).map(|m| m.as_str()).collect();
        if neg_a != neg_b {
            return Some(ui_text("涉及否定词变化，已保护原意"));
        }
        let num_a: Vec<String> = Self::extract_number_signatures(original)
            .iter()
            .map(|s| normalize_numeral(s))
            .collect();
        let num_b: Vec<String> = Self::extract_number_signatures(replacement)
            .iter()
            .map(|s| normalize_numeral(s))
            .collect();
        if num_a != num_b {
            return Some(ui_text("涉及数字/时间变化，需人工确认"));
        }
        None
    }

    pub fn classify_alias_risk(alias: &str, entry: &LexiconEntry) -> (EditRisk, Option<String>) {
        if WordPack::shared().is_some_and(|p| p.hears(alias, &entry.term)) {
            return (EditRisk::Low, None);
        }
        if let Some(reason) = Self::number_or_negation_risk(alias, &entry.term) {
            return (EditRisk::High, Some(reason));
        }
        if entry.history_aliases.iter().any(|s| s == alias) {
            return (EditRisk::Low, None);
        }
        let alias_compact: String = alias
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let term_compact: String = entry
            .term
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let alias_ascii = alias.is_ascii();
        let term_ascii = entry.term.is_ascii();
        if alias_ascii && term_ascii && !alias_compact.is_empty() && !term_compact.is_empty() {
            if alias_compact != term_compact {
                return (
                    EditRisk::High,
                    Some(ui_text_fmt(
                        "英文缩写拼写不同（{0} → {1}），请确认",
                        &[alias, entry.term.as_str()],
                    )),
                );
            }
            return (EditRisk::Low, None);
        }
        if entry.category == LexiconCategory::PeopleBrand
            && PinyinHelper::is_pure_cjk(alias)
            && alias.chars().count() <= 2
            && entry.note != "由纠错自动学习"
        {
            return (EditRisk::High, Some(ui_text("涉及人名/品牌词条，默认供确认")));
        }
        (EditRisk::Low, None)
    }

    /// Detects likely Chinese person names (e.g. "张总", "王老师", "给李明") in char indices.
    pub fn likely_person_name_ranges(
        chars: &[char],
        people_terms: &HashSet<String>,
    ) -> Vec<Range<usize>> {
        let mut ranges = Vec::new();
        let n = chars.len();
        let surnames = common_surnames();
        let common_words = protected_common_words();

        for term in people_terms {
            if !PinyinHelper::is_pure_cjk(term) {
                continue;
            }
            let t_chars: Vec<char> = term.chars().collect();
            if !(2..=4).contains(&t_chars.len()) || n < t_chars.len() {
                continue;
            }
            for i in 0..=(n - t_chars.len()) {
                if chars[i..i + t_chars.len()] == t_chars[..] {
                    ranges.push(i..i + t_chars.len());
                }
            }
        }

        for i in 0..n {
            if !surnames.contains(&chars[i]) {
                continue;
            }
            for &title in PERSON_TITLES {
                let t_chars: Vec<char> = title.chars().collect();
                let t_len = t_chars.len();
                if i + 1 + t_len <= n && chars[i + 1..i + 1 + t_len] == t_chars[..] {
                    ranges.push(i..i + 1 + t_len);
                }
            }
            let introduced = i >= 1 && PERSON_INTRODUCERS.contains(chars[i - 1]);
            let left_boundary = i == 0 || chars[i - 1].is_whitespace() || is_punctuation(chars[i - 1]);
            let standalone = left_boundary
                && [2usize, 3].iter().any(|&k| {
                    i + k <= n
                        && (i + k == n || chars[i + k].is_whitespace() || is_punctuation(chars[i + k]))
                });
            if introduced || standalone {
                if i + 2 <= n {
                    let s2: String = chars[i..i + 2].iter().collect();
                    if !common_words.contains(s2.as_str()) && PinyinHelper::is_pure_cjk(&s2) {
                        ranges.push(i..i + 2);
                    }
                }
                if i + 3 <= n {
                    let s3: String = chars[i..i + 3].iter().collect();
                    if PinyinHelper::is_pure_cjk(&s3) {
                        let tail2: String = chars[i + 1..i + 3].iter().collect();
                        if !common_words.contains(tail2.as_str()) {
                            ranges.push(i..i + 3);
                        }
                    }
                }
            }
        }
        ranges
    }

    // MARK: - Main Formatting Entrypoint

    pub fn format(
        raw_text: &str,
        scene: SceneMode,
        settings: &AppSettings,
        entries: &[LexiconEntry],
        external_polished_text: Option<&str>,
    ) -> FormatOutput {
        Self::format_for_action(raw_text, scene, settings, entries, external_polished_text, None)
    }

    /// `action` is set when `external_polished_text` was asked for with a feature shortcut.
    pub fn format_for_action(
        raw_text: &str,
        scene: SceneMode,
        settings: &AppSettings,
        entries: &[LexiconEntry],
        external_polished_text: Option<&str>,
        action: Option<DictationAction>,
    ) -> FormatOutput {
        let words = CommonWords::shared();
        Self::format_with_words(raw_text, scene, settings, entries, external_polished_text, action, words)
    }

    /// Near misses of a known name ("terroberg"). Ordinary words are never among them.
    pub(crate) fn sound_edits(
        text: &str, entries: &[LexiconEntry], settings: &AppSettings, aliases: &[TextEditItem], words: Option<&CommonWords>,
        context: &crate::SpellingContext,
    ) -> Vec<TextEditItem> {
        let Some(words) = words.filter(|_| settings.fix_sound_alikes) else { return Vec::new() };
        let mut taken = protected_ranges(text);
        taken.extend(aliases.iter().flat_map(|e| e.alias_ranges.iter().flatten()));
        let names = name_byte_ranges(text, &HashSet::new());
        let mut learned = context.name_edits(text, entries, words, &names, &mut taken);
        for &(start, end) in &names {
            if overlaps_any(&taken, (start, end)) { continue; }
            let heard = &text[start..end];
            if let Some(entry) = crate::sound_alike::name_variant(heard, entries, words) {
                learned.push(crate::sound_alike::edit(heard, entry, (start, end)));
                taken.push((start, end));
            }
        }
        taken.extend(names);
        learned.extend(crate::sound_alike::edits(text, entries, words, &taken, context));
        learned
    }

    /// Words in the prepared text that may be a misheard name. The model decides, the rules never replace these.
    pub fn sound_hints(prepared: &str, entries: &[LexiconEntry], settings: &AppSettings) -> Vec<SoundHint> {
        Self::sound_hints_with(prepared, entries, settings, CommonWords::shared())
    }

    pub(crate) fn sound_hints_with(
        prepared: &str, entries: &[LexiconEntry], settings: &AppSettings, words: Option<&CommonWords>,
    ) -> Vec<SoundHint> {
        words.filter(|_| settings.fix_sound_alikes)
            .map_or_else(Vec::new, |w| crate::sound_alike::hints(prepared, entries, w, &protected_ranges(prepared)))
    }

    pub(crate) fn format_with_words(
        raw_text: &str,
        scene: SceneMode,
        settings: &AppSettings,
        entries: &[LexiconEntry],
        external_polished_text: Option<&str>,
        action: Option<DictationAction>,
        words: Option<&CommonWords>,
    ) -> FormatOutput {
        Self::format_inner(raw_text, scene, settings, entries, external_polished_text, action, words, &Default::default())
    }

    pub fn format_with_context(
        raw_text: &str, scene: SceneMode, settings: &AppSettings, entries: &[LexiconEntry],
        external_polished_text: Option<&str>, action: Option<DictationAction>, context: &crate::SpellingContext,
    ) -> FormatOutput {
        Self::format_inner(raw_text, scene, settings, entries, external_polished_text, action, CommonWords::shared(), context)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn format_inner(
        raw_text: &str, scene: SceneMode, settings: &AppSettings, entries: &[LexiconEntry],
        external_polished_text: Option<&str>, action: Option<DictationAction>, words: Option<&CommonWords>,
        context: &crate::SpellingContext,
    ) -> FormatOutput {
        let trimmed_raw = raw_text.trim();
        if trimmed_raw.is_empty() {
            return FormatOutput {
                primary_text: String::new(),
                primary_style: CandidateStyle::Raw,
                candidates: Vec::new(),
                edits: Vec::new(),
                diff_segments: Vec::new(),
                applied_replacements: Vec::new(),
                corrections: Vec::new(),
                recommended_index: 0,
            };
        }

        let language = action.and_then(DictationAction::language);
        let effective_scene = if scene == SceneMode::Auto {
            SceneMode::General
        } else {
            scene
        };
        let coding_mode = effective_scene == SceneMode::Coding;
        let empty = crate::SpellingContext::default();
        let context = if settings.use_window_context && settings.fix_sound_alikes && !coding_mode && language.is_none() {
            context
        } else { &empty };

        let mut edits: Vec<TextEditItem> = Vec::new();
        let mut working = trimmed_raw.to_string();
        let mut edit_seq = 0usize;
        let mut next_id = |prefix: &str| {
            edit_seq += 1;
            format!("{prefix}-{edit_seq}")
        };

        // Step 1: Collect alias matches (coding mode keeps ASCII case-only aliases as suggestions)
        for mut e in collect_alias_edits(&working, entries) {
            e.id = next_id("alias");
            let is_case_only_ascii = e.original.is_ascii()
                && e.replacement.is_ascii()
                && e.original.eq_ignore_ascii_case(&e.replacement);
            e.applied = !((e.risk == EditRisk::High && !settings.auto_apply_high_risk_edits)
                || (coding_mode && is_case_only_ascii));
            edits.push(e);
        }
        let sound_start = edits.len();
        for mut item in Self::sound_edits(&working, entries, settings, &edits, words, context) {
            item.id = next_id("sound");
            edits.push(item);
        }
        let sound_end = edits.len();
        working = applying_aliases(&edits, &working);
        let after_safe_aliases = working.clone();

        // Step 2: Filler word stripping
        if settings.remove_fillers {
            for mut fe in collect_filler_edits(&working) {
                fe.id = next_id("filler");
                if let Some((start, end)) = edit_range(&fe, &working) {
                    if !(start == 0 && end == working.len()) {
                        working.replace_range(start..end, &fe.replacement);
                        fe.applied = true;
                        edits.push(fe);
                    }
                }
            }
        }

        // Step 3: Self-correction detection (high risk, suggestion-only by default)
        let mut self_corrected_preview: Option<String> = None;
        if settings.apply_self_correction {
            let sc_edits = collect_self_correction_edits(&working);
            if !sc_edits.is_empty() {
                let mut sc_working = working.clone();
                for mut sc in sc_edits {
                    sc.id = next_id("repair");
                    let should_auto = settings.auto_apply_high_risk_edits;
                    sc.applied = should_auto;
                    if let Some((s, e)) = edit_range(&sc, &sc_working) {
                        sc_working.replace_range(s..e, &sc.replacement);
                    }
                    if should_auto {
                        if let Some((s, e)) = edit_range(&sc, &working) {
                            working.replace_range(s..e, &sc.replacement);
                        }
                    }
                    edits.push(sc);
                }
                if sc_working != working {
                    self_corrected_preview =
                        Some(finalize_typography(&sc_working, settings, coding_mode));
                }
            }
        }

        // Step 4: Punctuation & CJK-ASCII spacing
        let before_typo = working.clone();
        let after_typo = finalize_typography(&before_typo, settings, coding_mode);
        if after_typo != before_typo {
            edits.push(TextEditItem::new(
                next_id("typo"),
                EditKind::PunctuationAndSpacing,
                EditRisk::Low,
                before_typo,
                after_typo.clone(),
                ui_text("规范中英混排空格与标点"),
                true,
                None,
                false,
            ));
            working = after_typo.clone();
        }

        // Step 5: Enumeration auto-bulleting
        let mut bulleted_text: Option<String> = None;
        if settings.auto_bulleted_list {
            if let Some(bulleted) = Self::format_enumeration(&working) {
                if bulleted != working {
                    let auto_bullet =
                        matches!(effective_scene, SceneMode::Notes | SceneMode::General);
                    edits.push(TextEditItem::new(
                        next_id("enum"),
                        EditKind::Enumeration,
                        EditRisk::Medium,
                        working.clone(),
                        bulleted.clone(),
                        ui_text("检测到「第一/第二/…」分点结构"),
                        auto_bullet,
                        None,
                        false,
                    ));
                    if auto_bullet {
                        working = bulleted.clone();
                    }
                    bulleted_text = Some(bulleted);
                }
            }
        }

        let was_bulleted = bulleted_text.as_deref() == Some(working.as_str());

        // Step 6: Punctuation style or chat-mode trailing period removal
        let effective_punct = settings.effective_punctuation_style(effective_scene);
        let mut added_punct_style_edit = false;
        if effective_punct != PunctuationStyle::Standard {
            let styled = Self::apply_punctuation_style(&working, effective_punct);
            if styled != working {
                let reason = if effective_punct == PunctuationStyle::Spaced {
                    ui_text("空格断句（聊天风）")
                } else {
                    ui_text("极简留空（无标点）")
                };
                edits.push(TextEditItem::new(
                    next_id("punct"),
                    EditKind::TonePolish,
                    EditRisk::Low,
                    working,
                    styled.clone(),
                    reason,
                    true,
                    None,
                    false,
                ));
                working = styled;
                added_punct_style_edit = true;
            }
        } else if effective_scene == SceneMode::Chat {
            let trimmed_period = drop_single_sentence_trailing_period(&working);
            if trimmed_period != working {
                edits.push(TextEditItem::new(
                    next_id("chat"),
                    EditKind::TonePolish,
                    EditRisk::Low,
                    working,
                    trimmed_period.clone(),
                    ui_text("聊天场景省略单句末尾句号"),
                    true,
                    None,
                    false,
                ));
                working = trimmed_period;
            }
        }

        // Step 7: External LLM rewrite — store normalized pre-punctuation-style AI text on LlmRewrite
        // so users can independently undo spaced/minimal punctuation in the HUD.
        let rule_working = working.clone();
        let normalized_ai = external_polished_text
            .map(str::trim).filter(|s| !s.is_empty())
            .map(|s| Self::finalize_typography(s, settings, coding_mode));
        // Never put a Chinese spelling back into a translation, where the name is written differently on purpose.
        let spellings: Vec<LexiconEntry> = if language.is_none() { Vec::new() } else {
            entries.iter().filter(|e| !e.term.chars().any(PinyinHelper::is_cjk_char)).cloned().collect()
        };
        let restorations = normalized_ai.as_deref().filter(|_| !coding_mode)
            .map(|s| spelling_edits(s, &after_safe_aliases, if language.is_none() { entries } else { &spellings },
                words.filter(|_| language.is_none() && settings.fix_sound_alikes),
                &edits[sound_start..sound_end], context))
            .unwrap_or_default();
        let ai_punct = settings.punctuation_style_for(effective_scene, action);
        let external_norm_owned = normalized_ai.as_deref().map(|s| applying_aliases(&restorations, s));
        let external_clean_owned = external_norm_owned.as_deref().map(|norm| {
            if ai_punct == PunctuationStyle::Standard {
                norm.to_string()
            } else {
                Self::apply_punctuation_style(norm, ai_punct)
            }
        });
        let external_clean = external_clean_owned.as_deref();
        let mut llm_applied = false;
        if let (Some(ext_norm), Some(ext)) = (external_norm_owned.as_deref(), external_clean) {
            // An unchanged answer is a successful polish, not a quality rejection.
            if (action.is_some() || restorations.is_empty()) && !ext.is_empty() && ext == rule_working
                && language.and_then(|l| Self::translation_review_note(ext, l)).is_none()
            {
                llm_applied = true;
            } else if !ext.is_empty() && (ext != rule_working || !restorations.is_empty()) {
                let quality_note = if let Some(language) = language {
                    Self::translation_review_note(ext_norm, language)
                } else if Self::effective_char_count(ext_norm) == 0 {
                    Some(ui_text("润色结果为空"))
                } else if let Some(note) = Self::language_review_note(
                    &after_safe_aliases, ext_norm, &settings.rewrite_custom_instruction,
                ) {
                    // A learned bilingual name may legitimately change script. Only a
                    // possible language switch needs a second dictionary scan.
                    let hints = Self::sound_hints_with(&after_safe_aliases, entries, settings, words);
                    let read = hints.iter().fold(after_safe_aliases.clone(), |text, hint| {
                        let adopted = ext_norm.contains(&hint.meant) && !text.contains(&hint.meant);
                        if adopted { text.replace(&hint.heard, &hint.meant) } else { text }
                    });
                    if read == after_safe_aliases {
                        Some(note)
                    } else {
                        Self::language_review_note(&read, ext_norm, &settings.rewrite_custom_instruction)
                    }
                } else {
                    None
                };
                let is_acceptable = quality_note.is_none();
                let reason = match (language, quality_note.as_deref()) {
                    (Some(l), None) => ui_text_fmt("翻译成 {0}", &[l.title()]),
                    (Some(_), Some(note)) => ui_text_fmt("翻译（{0}）", &[note]),
                    (None, None) => ui_text("AI 语义润色"),
                    (None, Some(note)) => ui_text_fmt("AI 润色（{0}）", &[note]),
                };
                edits.push(TextEditItem::new(
                    next_id("llm"),
                    EditKind::LlmRewrite,
                    EditRisk::High,
                    rule_working.clone(),
                    if is_acceptable { normalized_ai.as_deref().unwrap_or(ext_norm) } else { ext_norm },
                    reason,
                    is_acceptable,
                    quality_note,
                    false,
                ));
                if is_acceptable {
                    for mut edit in restorations {
                        edit.kind = EditKind::TermRestoration;
                        edit.id = next_id("spelling");
                        edit.reason = edit.kind.label();
                        edits.push(edit);
                    }
                    if ai_punct != PunctuationStyle::Standard
                        && !added_punct_style_edit
                        && ext != ext_norm
                    {
                        let p_reason = if ai_punct == PunctuationStyle::Spaced {
                            ui_text("空格断句（聊天风）")
                        } else {
                            ui_text("极简留空（无标点）")
                        };
                        edits.push(TextEditItem::new(
                            next_id("punct"),
                            EditKind::TonePolish,
                            EditRisk::Low,
                            ext_norm,
                            ext,
                            p_reason,
                            true,
                            None,
                            false,
                        ));
                    }
                    working = ext.to_string();
                    llm_applied = true;
                }
            }
        }

        // Step 8: Homophone & near-homophone suggestions (never silently applied)
        // Both hints below read Chinese speech. A translation was written, not heard.
        let translated = language.is_some() && llm_applied;
        let corrections = if settings.enable_homophone_hints && !translated {
            Self::find_correction_hints(&working, entries, settings.enable_fuzzy_pinyin)
        } else {
            Vec::new()
        };
        for hint in &corrections {
            if Self::number_or_negation_risk(&hint.original, &hint.replacement).is_some() {
                continue;
            }
            let already = edits
                .iter()
                .any(|e| e.original == hint.original && e.replacement == hint.replacement);
            if !already {
                let note = if hint.reason == CorrectionReason::FuzzyPinyin {
                    ui_text("模糊音近音，请人工确认")
                } else {
                    ui_text("同音词候选，未自动覆盖")
                };
                edits.push(TextEditItem::new(
                    next_id("homo"),
                    EditKind::Homophone,
                    EditRisk::High,
                    hint.original.clone(),
                    hint.replacement.clone(),
                    hint.reason.label(),
                    false,
                    Some(note),
                    true,
                ));
            }
        }

        // Step 9: Spoken number ITN suggestions (strictly suggestion-only)
        if !translated {
            for mut suggestion in spoken_number_suggestions(&working, settings.auto_space_cjk) {
                suggestion.id = next_id("number");
                edits.push(suggestion);
            }
        }

        let primary_text = if working.is_empty() {
            trimmed_raw.to_string()
        } else {
            working
        };
        let rule_style = if was_bulleted {
            CandidateStyle::Bulleted
        } else if effective_scene == SceneMode::Chat {
            CandidateStyle::Concise
        } else if effective_scene == SceneMode::Coding {
            CandidateStyle::Corrected
        } else {
            CandidateStyle::Polished
        };
        let primary_style = if llm_applied {
            CandidateStyle::AiPolished
        } else {
            rule_style
        };

        let style_alt = |s: String| {
            if effective_punct == PunctuationStyle::Standard {
                s
            } else {
                Self::apply_punctuation_style(&s, effective_punct)
            }
        };
        let corrected_only = style_alt(Self::finalize_typography(&after_safe_aliases, settings, coding_mode));
        let concise = style_alt(make_concise(&after_typo, effective_scene == SceneMode::Chat));
        let formal = style_alt(make_formal(&after_typo));
        let styled_bulleted = bulleted_text.map(style_alt);
        let styled_self_corrected = self_corrected_preview.map(style_alt);

        let mut raw_candidates: Vec<(CandidateStyle, String, bool, Option<String>)> = vec![(
            primary_style,
            primary_text.clone(),
            false,
            Some(if translated {
                ui_text("译文")
            } else if llm_applied {
                ui_text("AI 润色")
            } else {
                build_primary_note(&edits)
            }),
        )];
        if llm_applied && rule_working != primary_text {
            raw_candidates.push((
                CandidateStyle::Polished,
                rule_working,
                false,
                Some(ui_text(if translated { "未翻译" } else { "本地规则整理" })),
            ));
        }
        if let Some(sc) = styled_self_corrected {
            raw_candidates.push((
                CandidateStyle::SelfCorrected,
                sc,
                true,
                Some(ui_text("已删除改口前句 · 请核对原意")),
            ));
        }
        if let Some(ext) = external_clean {
            if !llm_applied {
                raw_candidates.push((
                    CandidateStyle::AiPolished,
                    ext.to_string(),
                    true,
                    Some(ui_text(if language.is_some() { "译文 · 请核对" } else { "AI 润色 · 请核对" })),
                ));
            }
        }
        if let Some(b) = styled_bulleted {
            if b != primary_text {
                raw_candidates.push((CandidateStyle::Bulleted, b, false, Some(ui_text("分点列表"))));
            }
        }
        if concise != primary_text {
            raw_candidates.push((
                CandidateStyle::Concise,
                concise,
                false,
                Some(ui_text("更精简")),
            ));
        }
        if formal != primary_text {
            raw_candidates.push((
                CandidateStyle::Formal,
                formal,
                true,
                Some(ui_text("书面正式 · 用词略有替换")),
            ));
        }
        if corrected_only != primary_text {
            raw_candidates.push((
                CandidateStyle::Corrected,
                corrected_only,
                false,
                Some(ui_text("保留口语")),
            ));
        }
        if trimmed_raw != primary_text {
            raw_candidates.push((
                CandidateStyle::Raw,
                trimmed_raw.to_string(),
                false,
                Some(ui_text("原始听写")),
            ));
        }
        if translated {
            // Rewordings of the original are no alternative to a translation. The original itself stays.
            raw_candidates.retain(|c| {
                matches!(c.0, CandidateStyle::AiPolished | CandidateStyle::Polished | CandidateStyle::Raw)
            });
        }

        let mut items: Vec<CandidateItem> = Vec::new();
        for (style, text, is_high_risk, note) in raw_candidates {
            let clean = text.trim();
            if clean.is_empty() || items.iter().any(|c| c.text == clean) {
                continue;
            }
            let bypass_sim = matches!(
                style,
                CandidateStyle::Raw
                    | CandidateStyle::SelfCorrected
                    | CandidateStyle::Bulleted
                    | CandidateStyle::Formal
                    | CandidateStyle::AiPolished
            ) || (llm_applied && style == CandidateStyle::Polished);
            if !bypass_sim && clean.chars().count() > 22 {
                let too_close = items.iter().any(|existing| {
                    existing.text.chars().count() > 22
                        && TextDiff::normalized_similarity(&existing.text, clean) >= 0.94
                });
                if too_close {
                    continue;
                }
            }
            let rank = items.len() + 1;
            items.push(CandidateItem::new(
                rank,
                style,
                clean,
                rank == 1,
                is_high_risk,
                note,
            ));
            if items.len() >= 5 {
                break;
            }
        }

        let applied_replacements = edits
            .iter()
            .filter(|e| e.applied && e.kind == EditKind::AliasCorrection)
            .map(|e| AppliedReplacement::new(e.original.clone(), e.replacement.clone()))
            .collect();

        let diff_segments = TextDiff::diff(trimmed_raw, &primary_text);
        FormatOutput {
            primary_text,
            primary_style,
            candidates: items,
            edits,
            diff_segments,
            applied_replacements,
            corrections,
            recommended_index: 0,
        }
    }

    /// Recomputes text deterministically from `raw_text` and each edit's `applied` flag.
    pub fn recompute_text(
        raw_text: &str,
        edits: &[TextEditItem],
        settings: &AppSettings,
        scene: SceneMode,
    ) -> String {
        Self::recompute_for_action(raw_text, edits, settings, scene, None)
    }

    pub fn recompute_for_action(
        raw_text: &str,
        edits: &[TextEditItem],
        settings: &AppSettings,
        scene: SceneMode,
        action: Option<DictationAction>,
    ) -> String {
        if !edits.iter().any(|e| e.applied) {
            return raw_text.to_string();
        }
        let coding_mode = scene == SceneMode::Coding;
        let mut text = if let Some(llm) = edits
            .iter()
            .find(|e| e.kind == EditKind::LlmRewrite && e.applied)
        {
            let mut out = apply_edits_of_kind(edits, &llm.replacement, EditKind::TermRestoration);
            for edit in edits
                .iter()
                .filter(|e| e.applied && e.kind == EditKind::Homophone)
            {
                out = replace_exact_once_or_all(&out, &edit.original, &edit.replacement);
            }
            let effective_punct = settings.punctuation_style_for(scene, action);
            if effective_punct != PunctuationStyle::Standard {
                let tone_edit = edits.iter().find(|e| e.kind == EditKind::TonePolish);
                if tone_edit.is_none_or(|e| e.applied) {
                    out = Self::apply_punctuation_style(&out, effective_punct);
                }
            }
            out
        } else {
            let mut out = applying_aliases(edits, raw_text.trim());

            for edit in edits.iter().filter(|e| e.applied) {
                match edit.kind {
                    EditKind::Homophone => {
                        out = replace_exact_once_or_all(&out, &edit.original, &edit.replacement);
                    }
                    EditKind::FillerRemoval | EditKind::SelfCorrection => {
                        if let Some((s, e)) = edit_range(edit, &out) {
                            out.replace_range(s..e, &edit.replacement);
                        }
                    }
                    EditKind::AliasCorrection
                    | EditKind::PunctuationAndSpacing
                    | EditKind::Enumeration
                    | EditKind::TonePolish
                    | EditKind::TermRestoration
                    | EditKind::LlmRewrite
                    | EditKind::SpokenNumber => {}
                }
            }

            if edits
                .iter()
                .any(|e| e.kind == EditKind::PunctuationAndSpacing && e.applied)
            {
                out = finalize_typography(&out, settings, coding_mode);
            }

            if edits
                .iter()
                .any(|e| e.kind == EditKind::Enumeration && e.applied)
            {
                if let Some(bulleted) = Self::format_enumeration(&out) {
                    out = bulleted;
                }
            }

            if edits
                .iter()
                .any(|e| e.kind == EditKind::TonePolish && e.applied)
            {
                let effective_punct = settings.effective_punctuation_style(scene);
                if effective_punct == PunctuationStyle::Standard {
                    out = drop_single_sentence_trailing_period(&out);
                } else {
                    out = Self::apply_punctuation_style(&out, effective_punct);
                }
            }

            out
        };

        for edit in edits
            .iter()
            .filter(|e| e.kind == EditKind::SpokenNumber && e.applied)
        {
            if let Some((s, e)) = edit_range(edit, &text) {
                text.replace_range(s..e, &edit.replacement);
            }
        }

        text.trim().to_string()
    }

    /// Alias for [`recompute_text`] matching edit-decision reapply semantics.
    pub fn reapply_with_decisions(
        raw_text: &str,
        edits: &[TextEditItem],
        settings: &AppSettings,
        scene: SceneMode,
    ) -> String {
        Self::recompute_text(raw_text, edits, settings, scene)
    }

    /// Convenience helper that overrides each edit's `applied` flag from `decisions` by edit `id`.
    pub fn reapply_with_decision_map(
        raw_text: &str,
        edits: &[TextEditItem],
        decisions: &HashMap<String, bool>,
        settings: &AppSettings,
        scene: SceneMode,
    ) -> String {
        let updated: Vec<TextEditItem> = edits
            .iter()
            .cloned()
            .map(|mut e| {
                if let Some(&flag) = decisions.get(&e.id) {
                    e.applied = flag;
                }
                e
            })
            .collect();
        Self::recompute_text(raw_text, &updated, settings, scene)
    }

    pub fn apply_aliases(text: &str, entries: &[LexiconEntry]) -> (String, Vec<AppliedReplacement>) {
        let edits: Vec<TextEditItem> = collect_alias_edits(text, entries)
            .into_iter()
            .filter(|e| e.applied)
            .collect();
        let out = applying_aliases(&edits, text);
        let applied = edits
            .into_iter()
            .map(|e| AppliedReplacement::new(e.original, e.replacement))
            .collect();
        (out, applied)
    }

    pub fn strip_fillers(text: &str) -> String {
        let mut result = text.to_string();
        for e in collect_filler_edits(text) {
            if let Some((s, end)) = edit_range(&e, &result) {
                result.replace_range(s..end, &e.replacement);
            }
        }
        result.trim().to_string()
    }

    pub fn resolve_self_corrections(text: &str) -> String {
        let mut out = text.to_string();
        for e in collect_self_correction_edits(text) {
            if let Some((s, end)) = edit_range(&e, &out) {
                out.replace_range(s..end, &e.replacement);
            }
        }
        out
    }

    pub fn normalize_punctuation(text: &str, coding_mode: bool) -> String {
        let mask = mask_protected_spans(text);
        let mut result = mask.masked.clone();
        if !coding_mode {
            for (re, rep) in punct_non_coding_regexes() {
                result = re.replace_all(&result, *rep).into_owned();
            }
        }
        for (re, rep) in punct_cleanup_regexes() {
            result = re.replace_all(&result, *rep).into_owned();
        }
        mask.restore(&result)
    }

    pub fn apply_cjk_spacing(text: &str) -> String {
        let mask = mask_protected_spans(text);
        let mut result = String::with_capacity(mask.masked.len());
        // Japanese normally keeps units like 午後3時 together. Scope this
        // exception to the current sentence in mixed-language dictation.
        for part in mask.masked.split_inclusive(['。', '！', '？', '!', '?', '\n']) {
            if part.chars().any(Self::is_kana) {
                result.push_str(part);
            } else {
                let mut spaced = part.to_owned();
                for (re, rep) in cjk_spacing_regexes() {
                    spaced = re.replace_all(&spaced, *rep).into_owned();
                }
                result.push_str(&spaced);
            }
        }
        mask.restore(&result)
    }

    pub fn finalize_typography(text: &str, settings: &AppSettings, coding_mode: bool) -> String {
        finalize_typography(text, settings, coding_mode)
    }

    pub fn apply_punctuation_style(text: &str, style: PunctuationStyle) -> String {
        if style == PunctuationStyle::Standard || text.is_empty() {
            return text.to_string();
        }
        static PROTECT: OnceLock<FancyRegex> = OnceLock::new();
        static SPACED_1: OnceLock<Regex> = OnceLock::new();
        static SPACED_2: OnceLock<FancyRegex> = OnceLock::new();
        static SPACED_3: OnceLock<Regex> = OnceLock::new();
        static MINIMAL_1: OnceLock<Regex> = OnceLock::new();
        static MINIMAL_2: OnceLock<FancyRegex> = OnceLock::new();
        static MINIMAL_3: OnceLock<Regex> = OnceLock::new();
        static HSPACE: OnceLock<Regex> = OnceLock::new();

        let protect_re = PROTECT.get_or_init(|| {
            FancyRegex::new(concat!(
                r"(?i)```[\s\S]*?```|`[^`]*`|",
                r"https?://[^\s，。！？；：、)」”]+|",
                r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}|",
                r"(?:[~.]?/|[A-Za-z]:\\)[\p{L}0-9._~:/\\-]+|",
                r"《[^》\n]+》|",
                r"[A-Za-z_][A-Za-z0-9_]*\([^()\n]*\)|",
                r"\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?|",
                r"(?<![0-9A-Za-z])v?\d+(?:\.\d+)+|",
                r"(?<![0-9])\d{1,2}[:：]\d{1,2}(?:[:：]\d{2})?(?![0-9])|",
                r"\b\d{1,3}(?:,\d{3})+\b|",
                r"[A-Za-z0-9]+_[A-Za-z0-9_]+|",
                r"(?m)^[ \t]*(?:\d{1,2}(?:\.(?=[ \t])|、)|[一二三四五六七八九十]+、)"
            ))
            .expect("punctuation protected regex")
        });

        let mut prefix = "\u{E002}Q".to_string();
        while text.contains(&prefix) {
            prefix.push('Q');
        }
        let mut ranges: Vec<(usize, usize)> = protect_re
            .find_iter(text)
            .map_while(Result::ok)
            .map(|m| (m.start(), m.end()))
            .collect();
        ranges.sort_by_key(|&(s, _)| s);
        let mut masked = text.to_string();
        let mut tokens: Vec<(String, String)> = Vec::new();
        for (start, end) in ranges.into_iter().rev() {
            let ph = format!("{prefix}{}\u{E003}", tokens.len());
            tokens.push((ph.clone(), masked[start..end].to_string()));
            masked.replace_range(start..end, &ph);
        }

        let s1 = SPACED_1.get_or_init(|| Regex::new(r"[，。；、]+").unwrap());
        let s2 = SPACED_2.get_or_init(|| {
            FancyRegex::new(r"(?<=[\p{Han}])[,;]+|[,;]+(?=[\p{Han}\s]|$)").unwrap()
        });
        let s3 = SPACED_3.get_or_init(|| Regex::new(r"[ \t]+([？！?!：)）”’」』》】])").unwrap());

        let mut out = s1.replace_all(&masked, " ").into_owned();
        out = s2.replace_all(&out, " ").into_owned();
        out = s3.replace_all(&out, "$1").into_owned();

        if style == PunctuationStyle::Minimal {
            let m1 = MINIMAL_1.get_or_init(|| Regex::new(r"[？！?!：]+").unwrap());
            let m2 = MINIMAL_2.get_or_init(|| {
                FancyRegex::new(r"(?<=[\p{Han}]):+|:(?=[\p{Han}\s]|$)").unwrap()
            });
            let m3 = MINIMAL_3.get_or_init(|| Regex::new(r"[ \t]+([)）”’」』》】])").unwrap());
            out = m1.replace_all(&out, " ").into_owned();
            out = m2.replace_all(&out, " ").into_owned();
            out = m3.replace_all(&out, "$1").into_owned();
        }

        let hs = HSPACE.get_or_init(|| Regex::new(r"[ \t]{2,}").unwrap());
        let lines: Vec<String> = out
            .split('\n')
            .map(|line| {
                let lead_end = line
                    .find(|c: char| c != ' ' && c != '\t')
                    .unwrap_or(line.len());
                let indent = &line[..lead_end];
                let rest = hs
                    .replace_all(&line[lead_end..], " ")
                    .trim_end_matches(|c| c == ' ' || c == '\t')
                    .to_string();
                if rest.is_empty() {
                    String::new()
                } else {
                    format!("{indent}{rest}")
                }
            })
            .collect();
        out = ws_newlines_regex()
            .replace_all(&lines.join("\n"), "\n\n")
            .trim_matches('\n')
            .to_string();
        for (ph, orig) in tokens {
            out = out.replace(&ph, &orig);
        }
        out
    }

    pub fn format_enumeration(text: &str) -> Option<String> {
        let blocked = protected_ranges(text);
        for group in ordinal_regexes() {
            let mut found: Vec<(usize, usize)> = Vec::new();
            let mut search_pos = 0usize;
            for (_marker, re) in group {
                let mut pos = search_pos;
                let mut matched = None;
                while pos <= text.len() {
                    match re.find_from_pos(text, pos) {
                        Ok(Some(m)) => {
                            let span = (m.start(), m.end());
                            if !overlaps_any(&blocked, span) {
                                matched = Some(span);
                                break;
                            }
                            if m.end() > pos {
                                pos = m.end();
                            } else if let Some(ch) = text[pos..].chars().next() {
                                pos += ch.len_utf8();
                            } else {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
                if let Some((s, e)) = matched {
                    found.push((s, e));
                    search_pos = e;
                } else {
                    break;
                }
            }

            if found.len() >= 2 {
                // A second list, a skipped number or “再次” would land inside the wrong item.
                let all = all_ordinals_regex()
                    .find_iter(text)
                    .map_while(Result::ok)
                    .filter(|m| !overlaps_any(&blocked, (m.start(), m.end())))
                    .count();
                if all != found.len() {
                    return None;
                }
                let mut lines: Vec<String> = Vec::new();
                let lead = text[..found[0].0].trim();
                if !lead.is_empty() {
                    lines.push(lead.to_string());
                }
                for i in 0..found.len() {
                    let start = found[i].1;
                    let end = if i + 1 < found.len() {
                        found[i + 1].0
                    } else {
                        text.len()
                    };
                    let body = text[start..end].trim();
                    if body.is_empty() {
                        return None;
                    }
                    let closing = if i + 1 == found.len() {
                        closing_remark_regex().find(body).ok().flatten().map(|m| m.start())
                    } else {
                        None
                    };
                    let (item, remark) = body.split_at(closing.unwrap_or(body.len()));
                    lines.push(format!("{}. {item}", i + 1));
                    if !remark.is_empty() {
                        lines.push(remark.trim().to_string());
                    }
                }
                if lines.len() >= 2 {
                    return Some(lines.join("\n"));
                }
            }
        }
        None
    }

    pub fn find_correction_hints(
        text: &str,
        entries: &[LexiconEntry],
        allow_fuzzy: bool,
    ) -> Vec<CorrectionHint> {
        let chars: Vec<char> = text.chars().collect();
        if chars.len() < 2 {
            return Vec::new();
        }
        let cjk_entries: Vec<&LexiconEntry> = entries
            .iter()
            .filter(|e| {
                e.enabled
                    && PinyinHelper::is_pure_cjk(&e.term)
                    && (2..=4).contains(&e.term.chars().count())
            })
            .collect();
        if cjk_entries.is_empty() {
            return Vec::new();
        }

        let people_terms: HashSet<String> = entries
            .iter()
            .filter(|e| e.category == LexiconCategory::PeopleBrand)
            .map(|e| e.term.clone())
            .collect();
        let name_ranges = Self::likely_person_name_ranges(&chars, &people_terms);

        let mut exact_by_pinyin: HashMap<&str, Vec<&LexiconEntry>> = HashMap::new();
        let mut fuzzy_by_pinyin: HashMap<String, Vec<&LexiconEntry>> = HashMap::new();
        for &entry in &cjk_entries {
            let syllables: Vec<&str> = entry.pinyin.split(' ').filter(|s| !s.is_empty()).collect();
            if syllables.len() != entry.term.chars().count() {
                continue;
            }
            exact_by_pinyin
                .entry(entry.pinyin.as_str())
                .or_default()
                .push(entry);
            if allow_fuzzy && (entry.pinned || entry.frequency >= 14) {
                let f_key = syllables
                    .iter()
                    .map(|s| PinyinHelper::fuzzy_normalize(s))
                    .collect::<Vec<_>>()
                    .join(" ");
                fuzzy_by_pinyin.entry(f_key).or_default().push(entry);
            }
        }

        let mut inside_quotes = vec![false; chars.len()];
        let mut quote_open = false;
        let mut backtick_open = false;
        for (i, &ch) in chars.iter().enumerate() {
            if ch == '“' || ch == '「' {
                quote_open = true;
            }
            if ch == '`' {
                inside_quotes[i] = true;
                backtick_open = !backtick_open;
                continue;
            }
            inside_quotes[i] = quote_open || backtick_open;
            if ch == '”' || ch == '」' {
                quote_open = false;
            }
        }

        let byte_to_char = build_byte_to_char_map(text, chars.len());
        for (bs, be) in protected_ranges(text) {
            let cs = byte_to_char[bs];
            let ce = byte_to_char[be];
            for slot in &mut inside_quotes[cs..ce] {
                *slot = true;
            }
        }

        let common_words = protected_common_words();
        let mut hints: Vec<CorrectionHint> = Vec::new();
        let mut seen_originals: HashSet<String> = HashSet::new();
        let mut seen_pairs: HashSet<String> = HashSet::new();

        let overlaps_name = |start: usize, end: usize| {
            name_ranges.iter().any(|r| r.start < end && start < r.end)
        };

        for length in [4usize, 3, 2] {
            if chars.len() < length {
                continue;
            }
            for start in 0..=(chars.len() - length) {
                let end = start + length;
                if inside_quotes[start] || overlaps_name(start, end) {
                    continue;
                }
                let slice: String = chars[start..end].iter().collect();
                if !PinyinHelper::is_pure_cjk(&slice)
                    || common_words.contains(slice.as_str())
                    || Self::contains_negation(&slice)
                    || !Self::extract_number_signatures(&slice).is_empty()
                    || seen_originals.contains(&slice)
                    || cjk_entries.iter().any(|e| e.term == slice)
                {
                    continue;
                }

                let analysis = PinyinHelper::analyze(&slice);
                if analysis.syllables.len() != length {
                    continue;
                }

                if let Some(matches) = exact_by_pinyin.get(analysis.joined.as_str()) {
                    let best = matches
                        .iter()
                        .copied()
                        .filter(|e| e.term != slice && !Self::contains_negation(&e.term))
                        .max_by_key(|e| (if e.pinned { 1000 } else { 0 }) + e.frequency);
                    if let Some(best) = best {
                        let pair_key = format!("{slice}->{}", best.term);
                        if seen_pairs.insert(pair_key) {
                            seen_originals.insert(slice.clone());
                            hints.push(CorrectionHint::new(
                                slice,
                                best.term.clone(),
                                CorrectionReason::PinyinHomophone,
                                if best.pinned { 0.92 } else { 0.84 },
                                Some(best.id),
                            ));
                        }
                        continue;
                    }
                }

                if allow_fuzzy {
                    let f_key = analysis
                        .syllables
                        .iter()
                        .map(|s| PinyinHelper::fuzzy_normalize(s))
                        .collect::<Vec<_>>()
                        .join(" ");
                    if let Some(matches) = fuzzy_by_pinyin.get(&f_key) {
                        let best = matches
                            .iter()
                            .copied()
                            .filter(|e| {
                                e.term != slice
                                    && !Self::contains_negation(&e.term)
                                    && PinyinHelper::compare_chinese_pinyin(&slice, &e.term, true)
                                        == MatchQuality::Fuzzy
                            })
                            .max_by_key(|e| (if e.pinned { 1000 } else { 0 }) + e.frequency);
                        if let Some(best) = best {
                            let pair_key = format!("{slice}->{}", best.term);
                            if seen_pairs.insert(pair_key) {
                                seen_originals.insert(slice.clone());
                                hints.push(CorrectionHint::new(
                                    slice,
                                    best.term.clone(),
                                    CorrectionReason::FuzzyPinyin,
                                    0.62,
                                    Some(best.id),
                                ));
                            }
                        }
                    }
                }
            }
        }

        hints.sort_by(|a, b| {
            b.confidence
                .partial_cmp(&a.confidence)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hints.truncate(4);
        hints
    }

    pub fn predict_associations(
        text: &str,
        rules: &[AssociationRule],
        entries: &[LexiconEntry],
        history: &[HistoryRecord],
        limit: usize,
    ) -> Vec<AssociationItem> {
        let trimmed = text.trim();
        if trimmed.is_empty() || limit == 0 {
            return Vec::new();
        }

        let mut scored: Vec<AssociationItem> = Vec::new();
        let mut seen_display: HashSet<String> = HashSet::new();
        let mut push = |item: AssociationItem| {
            let key = item.display_text.trim();
            if key.is_empty() || trimmed.ends_with(key) {
                return;
            }
            if seen_display.insert(key.to_string()) {
                scored.push(item);
            }
        };

        if let Some(token) = trailing_ascii_or_pinyin_token(trimmed) {
            if token.chars().count() >= 2 {
                let lowered = token.to_lowercase();
                let mut matches: Vec<&LexiconEntry> = entries
                    .iter()
                    .filter(|e| {
                        if !e.enabled || e.term.to_lowercase() == lowered {
                            return false;
                        }
                        let compact = e.pinyin.replace(' ', "");
                        e.term.to_lowercase().starts_with(&lowered)
                            || compact.starts_with(&lowered)
                            || e.initials.starts_with(&lowered)
                    })
                    .collect();
                matches.sort_by(|a, b| {
                    let sa = (if a.pinned { 100 } else { 0 }) + a.frequency;
                    let sb = (if b.pinned { 100 } else { 0 }) + b.frequency;
                    sb.cmp(&sa)
                });
                let tok_chars = token.chars().count();
                for entry in matches.into_iter().take(4) {
                    push(AssociationItem {
                        id: format!("lex-ascii-{}", entry.id),
                        display_text: entry.term.clone(),
                        insert_text: entry.term.clone(),
                        replace_trailing_length: tok_chars,
                        trigger: token.clone(),
                        source: AssociationSource::Lexicon,
                        score: 120.0 + entry.frequency as f64,
                    });
                }
            }
        }

        if let Some(cjk_tail) = trailing_cjk_token(trimmed) {
            let tail_chars: Vec<char> = cjk_tail.chars().collect();
            let max_len = tail_chars.len().min(4);
            for len in (1..=max_len).rev() {
                let prefix: String = tail_chars[tail_chars.len() - len..].iter().collect();
                let mut count = 0;
                for entry in entries {
                    if entry.enabled
                        && entry.term.starts_with(&prefix)
                        && entry.term.chars().count() > len
                        && entry.term.chars().count() <= 14
                    {
                        let remainder = &entry.term[prefix.len()..];
                        if !remainder.is_empty() {
                            push(AssociationItem {
                                id: format!("lex-cjk-{}", entry.id),
                                display_text: entry.term.clone(),
                                insert_text: remainder.to_string(),
                                replace_trailing_length: 0,
                                trigger: prefix.clone(),
                                source: AssociationSource::Lexicon,
                                score: 90.0 + (len * 8) as f64 + entry.frequency as f64 * 0.5,
                            });
                            count += 1;
                            if count >= 3 {
                                break;
                            }
                        }
                    }
                }
            }
        }

        let trimmed_chars: Vec<char> = trimmed.chars().collect();
        let tail_start_char = trimmed_chars.len().saturating_sub(28);
        let tail_window: String = trimmed_chars[tail_start_char..].iter().collect();
        let tail_char_count = trimmed_chars.len() - tail_start_char;

        let matching_rules: Vec<(&AssociationRule, usize)> = rules
            .iter()
            .filter_map(|rule| {
                if !rule.enabled || rule.trigger.is_empty() {
                    return None;
                }
                rfind_case_insensitive_end(&tail_window, &rule.trigger).map(|end| (rule, end))
            })
            .collect();

        let partial_triggers: HashSet<String> = matching_rules
            .iter()
            .filter_map(|(rule, end)| {
                let typed = &tail_window[*end..];
                if !typed.is_empty() && rule.suggestion.starts_with(typed) {
                    Some(rule.trigger.to_lowercase())
                } else {
                    None
                }
            })
            .collect();

        for (rule, end) in matching_rules {
            let typed = &tail_window[end..];
            let distance_from_end = typed.chars().count();
            let recency_bonus = (tail_char_count.saturating_sub(distance_from_end)) as f64 * 1.4;
            let length_bonus = rule.trigger.chars().count() as f64 * 4.5;
            let partial = partial_triggers.contains(&rule.trigger.to_lowercase());
            if partial && !rule.suggestion.starts_with(typed) {
                continue;
            }
            let remainder = if partial {
                &rule.suggestion[typed.len()..]
            } else {
                rule.suggestion.as_str()
            };
            let score = 50.0
                + rule.weight as f64
                + recency_bonus
                + length_bonus
                + if partial {
                    typed.chars().count() as f64 * 8.0
                } else {
                    0.0
                };
            push(AssociationItem {
                id: format!("rule-{}", rule.id),
                display_text: remainder.to_string(),
                insert_text: remainder.to_string(),
                replace_trailing_length: 0,
                trigger: rule.trigger.clone(),
                source: rule.source,
                score,
            });
        }

        let stripped_tail = trimmed.trim_matches(|c| matches!(c, '。' | '！' | '？' | '!' | '?' | '，' | ',' | ' '));
        let st_chars: Vec<char> = stripped_tail.chars().collect();
        let short_tail: String = st_chars[st_chars.len().saturating_sub(4)..].iter().collect();
        if short_tail.chars().count() >= 2 {
            for rec in history.iter().take(40) {
                let sentences: Vec<&str> = rec
                    .display_text()
                    .split(['。', '！', '？', '!', '?', '\n'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                if sentences.len() < 2 {
                    continue;
                }
                for i in 0..(sentences.len() - 1) {
                    if sentences[i].contains(&short_tail) {
                        let next = sentences[i + 1];
                        let len = next.chars().count();
                        if (4..=26).contains(&len) {
                            let with_period = format!("{next}。");
                            push(AssociationItem {
                                id: format!("hist-{}-{i}", rec.id),
                                display_text: with_period.clone(),
                                insert_text: with_period,
                                replace_trailing_length: 0,
                                trigger: short_tail.clone(),
                                source: AssociationSource::History,
                                score: 78.0,
                            });
                        }
                    }
                }
            }
        }

        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scored.truncate(limit);
        scored
    }

    pub fn apply_association(item: &AssociationItem, base_text: &str) -> String {
        if item.source != AssociationSource::Lexicon && item.replace_trailing_length == 0 {
            return format!("{base_text}{}", item.insert_text);
        }
        let end = base_text
            .char_indices()
            .rev()
            .find(|(_, ch)| !ch.is_whitespace())
            .map(|(idx, ch)| idx + ch.len_utf8())
            .unwrap_or(base_text.len());
        let before = &base_text[..end];
        let suffix = &base_text[end..];
        let count = item.replace_trailing_length;
        let before_chars: Vec<char> = before.chars().collect();
        let prefix: String = if count > 0 && before_chars.len() >= count {
            before_chars[..before_chars.len() - count].iter().collect()
        } else {
            before.to_string()
        };
        format!("{prefix}{}{suffix}", item.insert_text)
    }
}

// MARK: - Internal Helpers

fn is_ascii_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_punctuation(ch: char) -> bool {
    ch.is_ascii_punctuation()
        || "，。、；：！？（）【】《》“”‘’「」『』—…·～‧".contains(ch)
}

fn normalize_numeral(s: &str) -> String {
    let mut chars = s.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return match ch {
            '零' | '〇' => "0",
            '一' => "1",
            '二' | '两' => "2",
            '三' => "3",
            '四' => "4",
            '五' => "5",
            '六' => "6",
            '七' => "7",
            '八' => "8",
            '九' => "9",
            _ => return s.to_lowercase(),
        }
        .to_string();
    }
    s.to_lowercase()
}

fn overlaps(a: (usize, usize), b: (usize, usize)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

fn overlaps_any(blocked: &[(usize, usize)], span: (usize, usize)) -> bool {
    blocked.iter().any(|&b| overlaps(b, span))
}

pub(crate) fn protected_ranges(text: &str) -> Vec<(usize, usize)> {
    let (mut out, mut from) = (Vec::new(), 0);
    while let Some(m) = protected_regex().find_at(text, from) {
        let (start, mut end) = (m.start(), m.end());
        // "前端/后端", "1/3的人": a slash right after a word is "or", not the start of a path.
        if m.as_str().starts_with('/') {
            if let Some(prev) = text[..start].chars().next_back().filter(|c| c.is_alphanumeric()) {
                let tail = m.as_str()[1..].find(|c: char| !c.is_ascii()).unwrap_or(m.len() - 1);
                if tail == 0 { from = start + 1; continue; }
                if prev.is_ascii() { end = start + 1 + tail; }
            }
        }
        out.push((start, end));
        from = end;
    }
    out
}

fn available_literal_ranges(
    needle: &str,
    text: &str,
    blocked: &[(usize, usize)],
) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    text.match_indices(needle)
        .map(|(s, m)| (s, s + m.len()))
        .filter(|&span| !overlaps_any(blocked, span))
        .collect()
}

fn char_to_byte_offsets(text: &str) -> Vec<usize> {
    let mut offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    offsets.push(text.len());
    offsets
}

fn build_byte_to_char_map(text: &str, char_len: usize) -> Vec<usize> {
    let mut map = vec![char_len; text.len() + 1];
    for (ci, (bi, _)) in text.char_indices().enumerate() {
        map[bi] = ci;
    }
    map[text.len()] = char_len;
    map
}

fn name_byte_ranges(text: &str, people: &HashSet<String>) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let offsets = char_to_byte_offsets(text);
    ChineseFormatter::likely_person_name_ranges(&chars, people)
        .into_iter()
        .map(|r| (offsets[r.start], offsets[r.end]))
        .collect()
}

struct ProtectedMask {
    masked: String,
    tokens: Vec<(String, String)>,
}

impl ProtectedMask {
    fn restore(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (ph, orig) in &self.tokens {
            out = out.replace(ph, orig);
        }
        out
    }
}

fn mask_protected_spans(text: &str) -> ProtectedMask {
    let mut result = text.to_string();
    let mut tokens: Vec<(String, String)> = Vec::new();
    let mut prefix = "\u{E000}P".to_string();
    while text.contains(&prefix) {
        prefix.push('P');
    }
    let ranges = protected_ranges(text);
    for (start, end) in ranges.into_iter().rev() {
        let placeholder = format!("{prefix}{}\u{E001}", tokens.len());
        let original = result[start..end].to_string();
        tokens.push((placeholder.clone(), original));
        result.replace_range(start..end, &placeholder);
    }
    ProtectedMask {
        masked: result,
        tokens,
    }
}

fn edit_range(edit: &TextEditItem, text: &str) -> Option<(usize, usize)> {
    if edit.original.is_empty() {
        return None;
    }
    let blocked = protected_ranges(text);
    let ranges = available_literal_ranges(&edit.original, text, &blocked);
    let index = match edit.occurrence_from_end {
        Some(from_end) => ranges.len().checked_sub(1 + from_end)?,
        None => 0,
    };
    ranges.get(index).copied()
}

pub(crate) fn find_alias_matches(text: &str, alias: &str, blocked: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if alias.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let alias_bytes = alias.as_bytes();
    let starts_ascii = is_ascii_word_byte(alias_bytes[0]);
    let ends_ascii = is_ascii_word_byte(*alias_bytes.last().unwrap());
    let has_ascii_word = alias_bytes.iter().any(|&b| is_ascii_word_byte(b));

    let raw_matches: Vec<(usize, usize)> = if has_ascii_word && alias.is_ascii() && text.is_ascii() {
        // Matching the same spelling in the draft and the AI reply used to compile
        // a regex for every lookup. For ASCII, folding preserves all byte offsets.
        let needle = alias.to_ascii_lowercase();
        text.to_ascii_lowercase().match_indices(&needle)
            .map(|(s, m)| (s, s + m.len()))
            .collect()
    } else if has_ascii_word {
        let pat = format!("(?i){}", regex::escape(alias));
        let Ok(re) = Regex::new(&pat) else {
            return Vec::new();
        };
        re.find_iter(text).map(|m| (m.start(), m.end())).collect()
    } else {
        text.match_indices(alias)
            .map(|(s, m)| (s, s + m.len()))
            .collect()
    };

    raw_matches
        .into_iter()
        .filter(|&(s, e)| {
            let is_left_blocker = |b: u8| {
                b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'@' | b'/' | b'-')
            };
            let is_right_blocker = |idx: usize| {
                let b = bytes[idx];
                if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'@' | b'/' | b'-') {
                    return true;
                }
                b == b'.' && idx + 1 < bytes.len() && bytes[idx + 1].is_ascii_alphanumeric()
            };
            if starts_ascii && s > 0 && is_left_blocker(bytes[s - 1]) {
                return false;
            }
            if ends_ascii && e < bytes.len() && is_right_blocker(e) {
                return false;
            }
            !overlaps_any(blocked, (s, e))
        })
        .collect()
}

fn spelling_edits(result: &str, prepared: &str, entries: &[LexiconEntry], words: Option<&CommonWords>,
                  sounds: &[TextEditItem], context: &crate::SpellingContext) -> Vec<TextEditItem> {
    let blocked = protected_ranges(prepared);
    let protected_result = protected_ranges(result);
    let mut missing = HashMap::new();
    let active: Vec<_> = entries.iter().filter(|e| {
        if !e.enabled || e.term.is_empty() || !prepared.contains(&e.term) { return false; }
        let count = |s: &str, protected: &[(usize,usize)]| {
            find_alias_matches(s, &e.term, protected).iter()
                .filter(|&&(a,b)| s[a..b] == e.term).count()
        };
        let n = count(prepared, &blocked).saturating_sub(count(result, &protected_result));
        if n == 0 { return false; }
        missing.insert(e.term.clone(), n);
        true
    }).cloned().collect();
    let mut edits: Vec<_> = alias_edits(result, &active, true).into_iter().filter(|e| e.applied).collect();
    // The model does not see the window. Reconcile a retained mishearing only
    // where the exact same spelling occurred in the original recording.
    if !context.is_empty() {
        let mut excluded = protected_result.clone();
        excluded.extend(edits.iter().flat_map(|e| e.alias_ranges.iter().flatten()));
        for e in sounds.iter().filter(|e| context.rank(&e.replacement) > 0 && missing.contains_key(&e.replacement)) {
            let ranges = find_alias_matches(result, &e.original, &excluded);
            let heard: usize = sounds.iter().filter(|x| x.original == e.original && x.replacement == e.replacement)
                .map(|e| e.alias_ranges.as_ref().map_or(0, Vec::len)).sum();
            if ranges.is_empty() || ranges.len() > heard { continue; }
            excluded.extend(&ranges);
            let mut fix = e.clone();
            fix.alias_ranges = Some(ranges);
            edits.push(fix);
        }
    }
    if edits.is_empty() && active.len() == 1
        && prepared.trim_matches(|c: char| c.is_whitespace() || ".,!?。，！？".contains(c)) == active[0].term {
        if let Some(fix) = words.and_then(|w| crate::sound_alike::isolated_name(result, entries, w, &protected_result)) {
            if fix.replacement == active[0].term { return vec![fix]; }
        }
    }
    let mut totals = HashMap::new();
    for e in &edits {
        *totals.entry(e.replacement.clone()).or_insert(0) += e.alias_ranges.as_ref().map_or(0, Vec::len);
    }
    edits.retain(|e| totals[&e.replacement] <= missing[&e.replacement]);
    edits
}

fn spelling_variants(alias: &str, term: &str) -> Vec<String> {
    let n = alias.bytes().take_while(u8::is_ascii_alphabetic).count();
    if n < 2 || n >= term.len() || !term.bytes().all(|b| b.is_ascii_alphabetic())
        || !term[..n].eq_ignore_ascii_case(&alias[..n]) { return vec![]; }
    let stem = &alias[..n];
    let tail = alias[n..].trim_start_matches([' ', '.', '-', '·']);
    let suffix = &term[n..];
    let mixed = (1..=4).contains(&tail.chars().count()) && PinyinHelper::is_pure_cjk(tail);
    if !mixed && !tail.eq_ignore_ascii_case(suffix) { return vec![]; }
    let mut forms = vec![format!("{stem} {suffix}"), format!("{stem}.{suffix}")];
    if mixed {
        forms.extend([format!("{stem}{tail}"), format!("{stem} {tail}")]);
    }
    forms
}

pub(crate) fn collect_alias_edits(text: &str, entries: &[LexiconEntry]) -> Vec<TextEditItem> {
    alias_edits(text, entries, false)
}

fn phrase_boundaries() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(
        r"(?i)(?:等待|把握|找准|抓住|错过|选择|寻找|最佳|合适的)时机|度量|度数|度假|库文件|库函数|库目录|库存|\b(?:can|could|would|will|does|did|should|might|must)\s+[A-Za-z]+\s+do\b"
    ).expect("valid word boundaries"))
}

fn alias_edits(text: &str, entries: &[LexiconEntry], restoring: bool) -> Vec<TextEditItem> {
    let mut pairs: Vec<(&str, &LexiconEntry)> = Vec::new();
    let lower = text.to_lowercase();
    let mut generated = Vec::new();
    for entry in entries.iter().filter(|e| e.enabled) {
        for alias in entry.aliases.iter().filter(|a| !a.is_empty()) {
            if lower.contains(&alias.to_lowercase()) {
                pairs.push((alias.as_str(), entry));
            }
            if restoring || entry.history_aliases.contains(alias) {
                for form in spelling_variants(alias, &entry.term) {
                    if lower.contains(&form.to_lowercase()) { generated.push((form, entry)); }
                }
            }
        }
        if (restoring || !entry.history_aliases.is_empty()) && entry.term.len() >= 2
            && entry.term.bytes().all(|b| b.is_ascii_alphabetic()) {
            if lower.contains(&entry.term.to_ascii_lowercase()) {
                generated.push((entry.term.to_ascii_lowercase(), entry));
            }
            if restoring && entry.term.len() <= 8 && entry.term.bytes().all(|b| b.is_ascii_uppercase()) {
                let letters = entry.term.chars().map(|c| c.to_string()).collect::<Vec<_>>().join(" ");
                if lower.contains(&letters.to_ascii_lowercase()) { generated.push((letters, entry)); }
            }
        }
    }
    if !generated.is_empty() {
        let explicit: HashSet<_> = pairs.iter().map(|(alias, _)| alias.to_lowercase()).collect();
        for (form, entry) in &generated {
            if !explicit.contains(&form.to_lowercase()) { pairs.push((form, entry)); }
        }
    }
    if pairs.is_empty() { return vec![]; }
    pairs.sort_by(|lhs, rhs| {
        let lc = lhs.0.chars().count();
        let rc = rhs.0.chars().count();
        rc.cmp(&lc).then_with(|| lhs.0.cmp(rhs.0))
    });

    let people: HashSet<String> = entries
        .iter()
        .filter(|e| e.category == LexiconCategory::PeopleBrand)
        .map(|e| e.term.clone())
        .collect();
    let mut blocked = protected_ranges(text);
    let names = name_byte_ranges(text, &people);

    let contexts: Vec<_> = phrase_boundaries().find_iter(text).map(|m| (m.start(),m.end())).collect();
    let mut results: Vec<TextEditItem> = Vec::new();
    let mut seen_pairs: HashSet<String> = HashSet::new();

    for (alias, entry) in pairs {
        if entry.rejected_aliases.iter().any(|a| a.eq_ignore_ascii_case(alias)) { continue; }
        let key = format!("{}->{}", alias.to_lowercase(), entry.term);
        if !seen_pairs.insert(key) {
            continue;
        }
        let taught = entry.history_aliases.iter().any(|a| a == alias); // the owner corrected this exact word before
        let matches: Vec<(usize, usize)> = find_alias_matches(text, alias, &blocked)
            .into_iter()
            .filter(|&(s, e)| {
                // "Rust is fast." is how a sentence starts, also when the lexicon has "rust".
                if alias == entry.term && crate::edit_learning::capitalized(&text[s..e]) && crate::edit_learning::starts_sentence(&text[..s])
                    && crate::CommonWords::shared().is_some_and(|w| w.kind(alias) == Some(crate::WordKind::Word)) {
                    return false;
                }
                if (restoring || !entry.history_aliases.is_empty())
                    && contexts.iter().any(|&(a,b)| a < e && s < b && (s > a || e < b)) {
                    return false;
                }
                (taught || !(overlaps_any(&names, (s, e)) || is_plain_english(alias, &text[..s]))) && text[s..e] != entry.term
            })
            .collect();
        if matches.is_empty() {
            continue;
        }
        blocked.extend(matches.iter().copied());

        let (risk, note) = ChineseFormatter::classify_alias_risk(alias, entry);
        let mut item = TextEditItem::new(
            "",
            EditKind::AliasCorrection,
            risk,
            alias,
            entry.term.clone(),
            if risk == EditRisk::High {
                ui_text("高风险词库别名（未自动替换）")
            } else {
                ui_text("词库别名自动校正")
            },
            risk != EditRisk::High,
            note,
            false,
        );
        item.alias_ranges = Some(matches);
        results.push(item);
    }
    results
}

fn replace_exact_once_or_all(text: &str, original: &str, replacement: &str) -> String {
    if original.is_empty() {
        return text.to_string();
    }
    let mut blocked = protected_ranges(text);
    blocked.extend(name_byte_ranges(text, &HashSet::new()));
    let matches = find_alias_matches(text, original, &blocked);
    let mut out = text.to_string();
    for (s, e) in matches.into_iter().rev() {
        out.replace_range(s..e, replacement);
    }
    out
}

pub(crate) fn applying_aliases(edits: &[TextEditItem], text: &str) -> String {
    apply_edits_of_kind(edits, text, EditKind::AliasCorrection)
}

fn apply_edits_of_kind(edits: &[TextEditItem], text: &str, kind: EditKind) -> String {
    let aliases: Vec<&TextEditItem> = edits
        .iter()
        .filter(|e| e.applied && e.kind == kind)
        .collect();
    let mut planned: Vec<((usize, usize), &str)> = Vec::new();
    for edit in &aliases {
        if let Some(ref ranges) = edit.alias_ranges {
            for &r in ranges {
                planned.push((r, edit.replacement.as_str()));
            }
        }
    }
    planned.sort_by(|a, b| b.0 .0.cmp(&a.0 .0));
    let mut out = text.to_string();
    for ((s, e), rep) in planned {
        if e <= out.len() && out.is_char_boundary(s) && out.is_char_boundary(e) {
            out.replace_range(s..e, rep);
        }
    }
    for edit in aliases.into_iter().filter(|e| e.alias_ranges.is_none()) {
        out = replace_exact_once_or_all(&out, &edit.original, &edit.replacement);
    }
    out
}

fn collect_filler_edits(text: &str) -> Vec<TextEditItem> {
    let mut found: Vec<TextEditItem> = Vec::new();
    let mut working = text.to_string();

    for _ in 0..200 {
        let mut changed = false;
        for (re, risk, label_key) in filler_regexes() {
            let blocked = protected_ranges(&working);
            let picked = re.captures_iter(&working).find_map(|caps| {
                let m = caps.get(0)?;
                let span = (m.start(), m.end());
                if overlaps_any(&blocked, span) {
                    return None;
                }
                let keep_prefix = caps
                    .get(1)
                    .map(|g| g.as_str().to_string())
                    .unwrap_or_default();
                Some((span, m.as_str().to_string(), keep_prefix))
            });
            let Some(((s, e), full_str, keep_prefix)) = picked else {
                continue;
            };
            let removed = full_str[keep_prefix.len()..].trim();
            if removed.is_empty() || ChineseFormatter::contains_negation(removed) {
                continue;
            }
            if removed.starts_with("那个") && (!keep_prefix.is_empty() || full_str.contains('、')) {
                let (before, after) = (&working[..s], &working[e..]);
                if ["这个", "那个", "哪个", "这些", "那些"].iter().any(|w| before.ends_with(w))
                    || ["也", "都", "还", "和", "跟", "或", "不要"].iter().any(|w| after.starts_with(w)) {
                    continue;
                }
            }
            let after_count = available_literal_ranges(&full_str, &working, &blocked)
                .into_iter()
                .filter(|&(rs, _)| rs > s)
                .count();
            let reason = format!("{}「{removed}」", ui_text(label_key));
            let mut item = TextEditItem::new(
                "",
                EditKind::FillerRemoval,
                *risk,
                full_str,
                keep_prefix.clone(),
                reason,
                true,
                None,
                false,
            );
            item.occurrence_from_end = Some(after_count);
            found.push(item);
            working.replace_range(s..e, &keep_prefix);
            changed = true;
        }
        if !changed {
            break;
        }
    }
    found
}

fn collect_self_correction_edits(text: &str) -> Vec<TextEditItem> {
    let mut results: Vec<TextEditItem> = Vec::new();

    for cap_res in self_correction_clause_regex().captures_iter(text) {
        let Ok(caps) = cap_res else { break };
        let (Some(full), Some(old_m), Some(new_m)) = (caps.get(0), caps.get(1), caps.get(2)) else {
            continue;
        };
        let full_str = full.as_str();
        let old_clause = old_m.as_str().trim();
        let new_clause = new_m.as_str().trim();
        let prefix = extract_leading_subject_prefix(old_clause, new_clause);
        let replacement = format!("{prefix}{new_clause}");
        if replacement == full_str {
            continue;
        }
        let extra = ChineseFormatter::number_or_negation_risk(old_clause, &replacement);
        let note = match extra.as_deref() {
            Some(en) if !en.is_empty() && old_clause.chars().count() < 28 => {
                ui_text_fmt("会删去改口前表述（{0}）", &[en])
            }
            _ => ui_text("会删去改口前表述，默认不静默覆盖"),
        };
        results.push(TextEditItem::new(
            "",
            EditKind::SelfCorrection,
            EditRisk::High,
            full_str,
            replacement,
            ui_text("检测到中途改口，建议仅保留后半句"),
            false,
            Some(note),
            false,
        ));
    }

    if results.is_empty() {
        if let Some(caps) = self_correction_time_regex().captures(text) {
            if let (Some(full), Some(before), Some(old_t), Some(after), Some(new_t)) = (
                caps.get(0),
                caps.get(1),
                caps.get(2),
                caps.get(3),
                caps.get(4),
            ) {
                let replacement = format!("{}{}{}", before.as_str(), new_t.as_str(), after.as_str());
                results.push(TextEditItem::new(
                    "",
                    EditKind::SelfCorrection,
                    EditRisk::High,
                    full.as_str(),
                    replacement,
                    ui_text_fmt(
                        "检测到时间改口（{0} → {1}）",
                        &[old_t.as_str(), new_t.as_str()],
                    ),
                    false,
                    Some(ui_text("涉及时间/数字修改，请确认后再应用")),
                    false,
                ));
            }
        }
    }

    results
        .into_iter()
        .filter(|e| edit_range(e, text).is_some())
        .collect()
}

/// Day-level words a correction can move to. A new clause that names its own day must not
/// inherit the one the speaker just took back ("我明天去公司，不对，是后天去公司").
const DAY_WORDS: &[&str] = &[
    "大后天", "大前天", "今天", "明天", "后天", "昨天", "前天", "今晚", "明晚", "今早", "明早",
    "这周", "本周", "下周", "上周", "周末", "下个月", "这个月", "上个月", "今年", "明年", "去年",
];

fn names_its_own_day(text: &str) -> bool {
    DAY_WORDS.iter().any(|w| text.contains(w))
}

fn extract_leading_subject_prefix(old_clause: &str, new_clause: &str) -> String {
    const SUBJECTS: &[&str] = &["我们", "你们", "他们", "大家", "这边", "我", "你", "他"];
    const TIMES: &[&str] = &[
        "今天下午", "今天上午", "今天", "明天下午", "明天上午", "明天", "现在", "待会", "稍后",
    ];
    const PARTS: &[&str] = &["上午", "中午", "下午", "晚上", "早上", "凌晨", "夜里"];
    if SUBJECTS.iter().any(|s| new_clause.starts_with(s)) {
        return String::new();
    }
    // The new clause names its own day: only the speaker survives from the old one.
    if names_its_own_day(new_clause) {
        return SUBJECTS
            .iter()
            .find(|s| old_clause.starts_with(**s))
            .map(|s| s.to_string())
            .unwrap_or_default();
    }
    // The new clause names its own time of day ("下午三点"): keep the day, not the old half of it.
    let new_part = PARTS.iter().any(|p| new_clause.starts_with(p));
    for &subj in SUBJECTS {
        let Some(rest) = old_clause.strip_prefix(subj) else {
            continue;
        };
        if let Some(t) = TIMES.iter().find(|t| rest.starts_with(*t)) {
            let keep = if new_part {
                PARTS.iter().find_map(|p| t.strip_suffix(p)).unwrap_or(t)
            } else {
                t
            };
            if !new_clause.starts_with(keep) {
                return format!("{subj}{keep}");
            }
            return subj.to_string();
        }
        if new_clause
            .chars()
            .next()
            .is_some_and(|c| "先用改把去写发看做再换".contains(c))
        {
            return subj.to_string();
        }
    }
    String::new()
}

fn finalize_typography(text: &str, settings: &AppSettings, coding_mode: bool) -> String {
    let mask = mask_protected_spans(text);
    let mut out = mask.masked.clone();
    if settings.normalize_punctuation {
        out = ChineseFormatter::normalize_punctuation(&out, coding_mode);
    }
    if settings.auto_space_cjk {
        out = ChineseFormatter::apply_cjk_spacing(&out);
    }
    out = cleanup_whitespace(&out);
    mask.restore(&out)
}

fn cleanup_whitespace(text: &str) -> String {
    let collapsed = ws_spaces_regex().replace_all(text, "$1 ");
    ws_newlines_regex()
        .replace_all(&collapsed, "\n\n")
        .trim()
        .to_string()
}

fn drop_single_sentence_trailing_period(text: &str) -> String {
    let sentence_ends = text
        .chars()
        .filter(|&c| matches!(c, '。' | '！' | '？' | '!' | '?'))
        .count();
    let len = text.chars().count();
    if sentence_ends <= 1 && (2..=28).contains(&len) {
        if let Some(stripped) = text.strip_suffix('。') {
            return stripped.to_string();
        }
    }
    text.to_string()
}

fn make_concise(text: &str, is_chat: bool) -> String {
    let mask = mask_protected_spans(text);
    let mut result = mask.masked.clone();
    const SOFTENERS: &[&str] = &[
        "顺便说一下，",
        "我个人觉得，",
        "我个人觉得",
        "大概就是",
        "基本就是",
        "简单来说，",
        "简单来说",
        "稍微",
        "的话，",
    ];
    for &s in SOFTENERS {
        result = result.replace(s, if s == "的话，" { "，" } else { "" });
    }
    result = cleanup_whitespace(&result);
    if is_chat || result.chars().count() <= 24 {
        result = drop_single_sentence_trailing_period(&result);
    }
    mask.restore(&result)
}

fn make_formal(text: &str) -> String {
    let mask = mask_protected_spans(text);
    let mut result = mask.masked.clone();
    const REPLACEMENTS: &[(&str, &str)] = &[
        ("看一下", "查阅一下"),
        ("测一下", "测试一下"),
        ("跑通", "完成联调验证"),
        ("弄好", "整理完成"),
        ("搞定", "处理完成"),
        ("发你", "发送给您"),
        ("给你", "给您"),
        ("麻烦", "烦请"),
    ];
    for &(k, v) in REPLACEMENTS {
        result = result.replace(k, v);
    }
    if let Some(last) = result.chars().last() {
        if !"。！？!?；;….」』”".contains(last) {
            let latin = !PinyinHelper::contains_cjk(text) && !text.chars().any(ChineseFormatter::is_kana)
                && text.chars().any(|c| c.is_ascii_alphabetic());
            result.push(if latin { '.' } else { '。' });
        }
    }
    mask.restore(&result)
}

fn build_primary_note(edits: &[TextEditItem]) -> String {
    let applied = edits.iter().filter(|e| e.applied).count();
    let suggested = edits.iter().filter(|e| !e.applied).count();
    let a = applied.to_string();
    let s = suggested.to_string();
    if applied == 0 && suggested == 0 {
        ui_text("无需改动")
    } else if applied > 0 && suggested > 0 {
        ui_text_fmt("已自动处理 {0} 处 · 另有 {1} 项建议", &[&a, &s])
    } else if applied > 0 {
        ui_text_fmt("已安全处理 {0} 处 · 可逐项撤销", &[&a])
    } else {
        ui_text_fmt("保留原文 · 有 {0} 项待确认建议", &[&s])
    }
}

fn canonical_chinese_numeral(s: &str) -> String {
    s.replace('〇', "零").replace('两', "二")
}

/// Formats `0..=65535` into canonical simplified Chinese cardinal form matching ICU `zh_CN` spellOut.
pub fn format_chinese_cardinal(n: u32) -> String {
    const DIGITS: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    if n == 0 {
        return "零".to_string();
    }
    let mut out = String::new();
    let wan = n / 10_000;
    let rem = n % 10_000;
    if wan > 0 {
        out.push(DIGITS[wan as usize]);
        out.push('万');
        if rem == 0 {
            return out;
        }
        if rem < 1_000 {
            out.push('零');
        }
    }
    let qian = rem / 1_000;
    let bai = (rem % 1_000) / 100;
    let shi = (rem % 100) / 10;
    let ge = rem % 10;
    let mut need_zero = false;
    if qian > 0 {
        out.push(DIGITS[qian as usize]);
        out.push('千');
    }
    if bai > 0 {
        out.push(DIGITS[bai as usize]);
        out.push('百');
    } else if qian > 0 && (shi > 0 || ge > 0) {
        need_zero = true;
    }
    if shi > 0 {
        if need_zero {
            out.push('零');
            need_zero = false;
        }
        if !(wan == 0 && qian == 0 && bai == 0 && shi == 1) {
            out.push(DIGITS[shi as usize]);
        }
        out.push('十');
    } else if (qian > 0 || bai > 0) && ge > 0 {
        need_zero = true;
    }
    if ge > 0 {
        if need_zero {
            out.push('零');
        }
        out.push(DIGITS[ge as usize]);
    }
    out
}

/// Strictly parses a Chinese spoken cardinal integer in `0..=65535`, verifying round-trip
/// equality with canonical `zh_CN` spellOut (matching macOS `NumberFormatter.spellOut`).
pub fn parse_chinese_cardinal(raw: &str) -> Option<u32> {
    let spoken = canonical_chinese_numeral(raw);
    if spoken.is_empty() {
        return None;
    }
    if spoken == "零" {
        return Some(0);
    }
    let mut total: u32 = 0;
    let mut current_digit: Option<u32> = None;
    let mut last_unit: u32 = u32::MAX;

    for ch in spoken.chars() {
        if let Some(d) = match ch {
            '零' => Some(0),
            '一' => Some(1),
            '二' => Some(2),
            '三' => Some(3),
            '四' => Some(4),
            '五' => Some(5),
            '六' => Some(6),
            '七' => Some(7),
            '八' => Some(8),
            '九' => Some(9),
            _ => None,
        } {
            if d == 0 {
                if current_digit.is_some() {
                    return None;
                }
            } else {
                if current_digit.is_some() {
                    return None;
                }
                current_digit = Some(d);
            }
        } else if let Some(unit) = match ch {
            '十' => Some(10),
            '百' => Some(100),
            '千' => Some(1_000),
            '万' => Some(10_000),
            _ => None,
        } {
            if unit >= last_unit {
                return None;
            }
            let mult = match current_digit.take() {
                Some(d) => d,
                None if unit == 10 && total == 0 => 1,
                None => return None,
            };
            total = total.checked_add(mult.checked_mul(unit)?)?;
            last_unit = unit;
        } else {
            return None;
        }
    }
    if let Some(d) = current_digit {
        total = total.checked_add(d)?;
    }
    if total <= 65_535 && format_chinese_cardinal(total) == spoken {
        Some(total)
    } else {
        None
    }
}

fn spoken_number_suggestions(text: &str, add_spacing: bool) -> Vec<TextEditItem> {
    if !(text.contains("百分之") || text.contains("端口") || text.contains("版本")) {
        return Vec::new();
    }
    let blocked = protected_ranges(text);
    let mut suggestions = Vec::new();

    for cap_res in spoken_number_regex().captures_iter(text) {
        let Ok(caps) = cap_res else { break };
        let Some(full) = caps.get(0) else { continue };
        let span = (full.start(), full.end());
        if overlaps_any(&blocked, span) {
            continue;
        }
        let (group, num_str) = if let Some(g) = caps.get(1) {
            (1, g.as_str())
        } else if let Some(g) = caps.get(2) {
            (2, g.as_str())
        } else if let Some(g) = caps.get(3) {
            (3, g.as_str())
        } else {
            continue;
        };
        let Some(parsed) = parse_chinese_cardinal(num_str) else {
            continue;
        };
        let mut replacement = match group {
            1 => format!("{parsed}%"),
            2 => format!("端口{}{parsed}", if add_spacing { " " } else { "" }),
            _ => {
                let Some(dec) = caps.get(4) else { continue };
                let digits: String = canonical_chinese_numeral(dec.as_str())
                    .chars()
                    .map(|c| normalize_numeral(&c.to_string()))
                    .collect();
                format!("{parsed}.{digits}{}版本", if add_spacing { " " } else { "" })
            }
        };
        if add_spacing && group != 2 {
            if let Some(left) = text[..span.0].chars().next_back() {
                if PinyinHelper::is_cjk_char(left) {
                    replacement.insert(0, ' ');
                }
            }
        }
        if add_spacing && group != 3 {
            if let Some(right) = text[span.1..].chars().next() {
                if PinyinHelper::is_cjk_char(right) {
                    replacement.push(' ');
                }
            }
        }
        let original = full.as_str();
        if available_literal_ranges(original, text, &blocked).len() != 1 {
            continue;
        }
        suggestions.push(TextEditItem::new(
            "",
            EditKind::SpokenNumber,
            EditRisk::High,
            original,
            replacement,
            ui_text("口述数字转写，请核对"),
            false,
            Some(ui_text("仅建议，确认后替换")),
            false,
        ));
    }
    suggestions
}

fn trailing_ascii_or_pinyin_token(text: &str) -> Option<String> {
    let mut chars: Vec<char> = Vec::new();
    for ch in text.chars().rev() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            chars.push(ch);
        } else {
            break;
        }
    }
    if chars.is_empty() {
        None
    } else {
        chars.reverse();
        Some(chars.into_iter().collect())
    }
}

fn trailing_cjk_token(text: &str) -> Option<String> {
    let mut chars: Vec<char> = Vec::new();
    for ch in text.chars().rev() {
        if PinyinHelper::is_cjk_char(ch) {
            chars.push(ch);
        } else {
            break;
        }
    }
    if chars.is_empty() {
        None
    } else {
        chars.reverse();
        Some(chars.into_iter().collect())
    }
}

/// Finds the last case-insensitive match of `needle` in `haystack` and returns the ending byte
/// offset inside `haystack`.
fn rfind_case_insensitive_end(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let pat = format!("(?i){}", regex::escape(needle));
    let re = Regex::new(&pat).ok()?;
    re.find_iter(haystack).last().map(|m| m.end())
}
