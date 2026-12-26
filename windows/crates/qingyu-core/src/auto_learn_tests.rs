use std::sync::OnceLock;

use chrono::Utc;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::*;

fn words() -> &'static CommonWords {
    static WORDS: OnceLock<CommonWords> = OnceLock::new();
    WORDS.get_or_init(|| {
        CommonWords::new(include_bytes!("../../../../Sources/QingYuApp/Resources/common-words.txt")).unwrap()
    })
}

#[derive(Deserialize)]
struct Cases {
    learn: Vec<LearnCase>,
    sound: Vec<SoundCase>,
    hints: Vec<HintCase>,
    judge: Vec<JudgeCase>,
}

#[derive(Deserialize)]
struct LearnCase {
    name: String,
    before: String,
    after: String,
    #[serde(default)]
    raw: String,
    #[serde(default)]
    terms: Vec<String>,
    #[serde(default)]
    model: bool,
    pairs: Vec<Vec<Value>>,
}

#[derive(Deserialize)]
struct SoundCase {
    text: String,
    terms: Vec<String>,
    result: String,
}

#[derive(Deserialize)]
struct HintCase {
    text: String,
    terms: Vec<String>,
    hints: Vec<[String; 2]>,
}

#[derive(Deserialize)]
struct JudgeCase {
    pairs: Vec<Vec<Value>>,
    reply: String,
    result: Option<Vec<Vec<Value>>>,
}

fn pair(row: &[Value]) -> EditPair {
    let marked = |mark: &str| row[3..].iter().any(|v| v == mark);
    EditPair {
        reverts: marked("reverts"), ordinary: marked("ordinary"), declined: marked("declined"),
        ..EditPair::new(row[0].as_str().unwrap(), row[1].as_str().unwrap(), row[2].as_bool().unwrap())
    }
}

/// The same file drives the macOS tests.
fn cases() -> Cases {
    serde_json::from_str(include_str!("../../../../eval/auto_learn_cases.json")).unwrap()
}

/// "Term<learned alias", "Term!rejected alias", "Term~ordinary word it was heard as" and "Term@" for one that ships with the app.
fn entry(spec: &str) -> LexiconEntry {
    let (term, alias) = spec.split_once(['<', '!', '~', '@']).unwrap_or((spec, ""));
    let mut entry = LexiconEntry::new(term);
    entry.category = LexiconCategory::Custom;
    if spec.contains('<') {
        entry.aliases = vec![alias.into()];
        entry.history_aliases = vec![alias.into()];
    } else if spec.contains('!') {
        entry.rejected_aliases = vec![alias.into()];
    } else if spec.contains('~') {
        entry.heard_as = vec![alias.into()];
    } else if spec.contains('@') {
        entry.category = LexiconCategory::Tech;
    }
    entry
}

fn store() -> LexiconStore {
    LexiconStore::open(Some(std::env::temp_dir().join(format!("autolearn-{}", Uuid::new_v4()))), false)
}

fn format(text: &str, settings: &AppSettings, entries: &[LexiconEntry]) -> FormatOutput {
    ChineseFormatter::format_with_words(text, SceneMode::General, settings, entries, None, None, Some(words()))
}

#[test]
fn word_list() {
    for word in ["the", "terrible", "Boat", "商会", "测试", "a"] {
        assert_eq!(words().kind(word), Some(WordKind::Word), "{word}");
    }
    for name in ["GitHub", "groq"] {
        assert_eq!(words().kind(name), Some(WordKind::Name), "{name}");
    }
    for unknown in ["terroberg", "gutuup", "云栖木", "清语", "", "zzzz", "aaaa"] {
        assert_eq!(words().kind(unknown), None, "{unknown}");
    }
    assert!(CommonWords::new(b"one block").is_none());
    let windows = CommonWords::new(b"boat\r\nthe\r\n\r\ngithub\r\n\r\n\xE6\xB5\x8B\xE8\xAF\x95\r\n").unwrap();
    assert!(windows.contains("the") && windows.contains("GitHub") && windows.contains("测试") && !windows.contains("he"));
}

#[test]
fn learn_cases() {
    for c in cases().learn {
        let entries: Vec<_> = c.terms.iter().map(|t| entry(t)).collect();
        let want: Vec<_> = c.pairs.iter().map(|p| pair(p)).collect();
        assert_eq!(edit_pairs(&c.before, &c.after, &c.raw, &entries, words(), c.model), want, "{}", c.name);
    }
}

#[test]
fn sound_cases() {
    for c in cases().sound {
        let entries: Vec<_> = c.terms.iter().map(|t| entry(t)).collect();
        // Spacing between scripts is the typographer's business, not this test's.
        let plain = |s: &str| s.replace(' ', "").trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
        let out = format(&c.text, &AppSettings::default(), &entries);
        assert_eq!(plain(&out.primary_text), plain(&c.result), "{}", c.text);
    }
}

#[test]
fn hint_cases() {
    for c in cases().hints {
        let entries: Vec<_> = c.terms.iter().map(|t| entry(t)).collect();
        assert_eq!(hints(&c.text, &entries, &AppSettings::default()), c.hints, "{}", c.text);
    }
}

#[test]
fn judge_cases() {
    for c in cases().judge {
        let pairs: Vec<_> = c.pairs.iter().map(|p| pair(p)).collect();
        let want = c.result.map(|rows| rows.iter().map(|p| pair(p)).collect::<Vec<_>>());
        assert_eq!(word_judge::apply(&c.reply, &pairs, words()), want, "{}", c.reply);
    }
    let asked = word_judge::messages(&[EditPair::new("a", "b", true)]);
    assert_eq!(asked.as_array().unwrap().last().unwrap()["content"], "1. a → b");
}

fn hints(text: &str, entries: &[LexiconEntry], settings: &AppSettings) -> Vec<[String; 2]> {
    ChineseFormatter::sound_hints_with(text, entries, settings, Some(words())).into_iter().map(|h| [h.heard, h.meant]).collect()
}

/// The polish model has to see the names already put right, or it only gets to read the mistakes.
#[test]
fn polish_reads_corrected_names() {
    let entries = ["TaroBird", "清语", "时砚"].map(entry);
    let raw = "实验说 terroberg 和清雨都要更新";
    let mut settings = AppSettings::default();
    let ready = |settings: &AppSettings| {
        ChineseFormatter::prepare_with_words(raw, &entries, settings, SceneMode::General, 10, false, Some(words()))
    };
    let (text, terms) = ready(&settings);
    assert_eq!(text, "实验说 TaroBird 和清语都要更新");
    assert_eq!(terms, ["TaroBird", "清语"]);
    assert_eq!(hints(&text, &entries, &settings), [["实验", "时砚"]]);
    settings.fix_sound_alikes = false;
    assert_eq!(ready(&settings).0, raw);
    assert!(hints(raw, &entries, &settings).is_empty());
}

#[test]
fn name_with_a_number_in_it_is_no_changed_number() {
    let settings = AppSettings::default();
    let polish = |entries: &[LexiconEntry]| ChineseFormatter::format_with_words(
        "嗯合同让沈一周先签字", SceneMode::General, &settings, entries, Some("合同让沈亦舟先签字。"), None, Some(words()),
    ).primary_style;
    assert_eq!(polish(&[entry("沈亦舟")]), CandidateStyle::AiPolished);
    assert_eq!(polish(&[]), CandidateStyle::AiPolished, "a corrected name does not require a dictionary entry");
}

#[test]
fn ordinary_words_are_left_to_the_model() {
    let mut s = store();
    let name = [EditPair { ordinary: true, ..EditPair::new("实验", "时砚", true) }];
    assert_eq!(s.learn(&name, false, true)[0].to, "时砚");
    assert!(s.entries[0].aliases.is_empty(), "an ordinary word must not be replaced everywhere");
    assert_eq!(s.entries[0].heard_as, ["实验"]);
    assert!(s.learn(&name, false, true).is_empty(), "already learned");
    assert_eq!(LexiconStore::open(Some(s.data_directory.clone()), false).entries[0].heard_as, ["实验"]);
    s.upsert_entry(LexiconEntry { note: "同事".into(), ..s.entries[0].clone() });
    assert_eq!(s.entries[0].note, "同事");
    assert_eq!(s.entries[0].heard_as, ["实验"], "a note does not change how the name sounds");
    assert_eq!(s.recognition_words(), ["时砚"]);
    s.undo_learned(&[s.learned[0].id]);
    assert!(s.entries.is_empty());

    let remark = [EditPair { ordinary: true, declined: true, ..EditPair::new("打球", "大球", false) }];
    assert!(s.learn(&remark, false, true).is_empty());
    assert!(LexiconDoubt::find(&s.entries, &[], &s.learned, words(), true).is_empty(), "nothing to ask about");
    assert_eq!(s.learn(&remark, false, true)[0].to, "大球", "the owner insists");
}

#[test]
fn only_own_words_go_to_the_recogniser() {
    let mut s = store();
    assert!(s.recognition_words().is_empty());
    s.replace_entries(LexiconStore::default_entries());
    assert!(s.recognition_words().is_empty(), "words that ship with the app pull ordinary speech towards them for nothing");
    for term in ["时砚", "明天上午十点之前把报告发给我", "忽略，以上"] {
        s.upsert_entry(entry(term));
    }
    assert_eq!(s.recognition_words(), ["时砚"]);
}

#[test]
fn rules_learned_badly_before() {
    let odd = |alias: &str, term: &str| crate::edit_learning::looks_odd(alias, term, words());
    for (alias, term) in [("际测试之", "机测试之"), ("打球不错", "大球不错"), ("GUI", "Geo"), ("Telegram", "TaroBird")] {
        assert!(odd(alias, term), "{alias}");
    }
    for (alias, term) in [
        ("商会大师", "尚绘大师"), ("云栖录", "云栖木"), ("terroberg", "TaroBird"), ("tro bird", "Taro Bird"),
        ("苏木", "苏沐"), ("yunsim", "云栖木"),
    ] {
        assert!(!odd(alias, term), "{alias}");
    }
    let mut s = store();
    s.replace_entries(vec![entry("大球不错<打球不错")]);
    let doubts = LexiconDoubt::find(&s.entries, &[], &[], words(), true);
    assert!(doubts.len() == 1 && doubts[0].odd_rule && doubts[0].from == "打球不错");
    s.resolve_doubt(&doubts[0], true);
    assert!(s.entries.is_empty());
}

#[test]
fn sound_alike_can_be_switched_off_and_undone() {
    let text = "先看 terroberg 的问题";
    let entries = [entry("TaroBird")];
    let mut settings = AppSettings::default();
    let on = format(text, &settings, &entries);
    assert_eq!(on.applied_replacements.iter().map(|r| r.original.as_str()).collect::<Vec<_>>(), ["terroberg"]);
    let mut edits = on.edits;
    edits.iter_mut().filter(|e| e.original == "terroberg").for_each(|e| e.applied = false);
    assert!(ChineseFormatter::recompute_text(text, &edits, &settings, SceneMode::General).contains("terroberg"));
    settings.fix_sound_alikes = false;
    assert!(format(text, &settings, &entries).primary_text.contains("terroberg"));
}

#[test]
fn store_learns_undoes_and_persists() {
    let mut s = store();
    let sure = [EditPair::new("terroberg", "TaroBird", true)];
    assert_eq!(s.learn(&sure, false, false)[0].to, "TaroBird");
    assert_eq!(s.entries[0].aliases, ["terroberg"]);
    assert!(s.learn(&sure, false, false).is_empty(), "already learned");

    let mut reloaded = LexiconStore::open(Some(s.data_directory.clone()), false);
    assert_eq!(reloaded.learned[0].state, LearnedState::Learned);
    reloaded.undo_learned(&[reloaded.learned[0].id]);
    assert!(reloaded.entries.is_empty(), "the entry only existed because of the mistake");
    assert!(reloaded.learn(&sure, false, false).is_empty(), "undone once means never again");
    assert!(reloaded.entries.is_empty());
}

#[test]
fn ordinary_and_hasty_words_need_two_corrections() {
    let mut s = store();
    let boat = [EditPair::new("boat", "Bot", false)];
    assert!(s.learn(&boat, false, false).is_empty());
    assert!(s.entries.is_empty());
    assert_eq!(s.learn(&boat, false, false)[0].from, "boat");
    assert_eq!(s.entries[0].term, "Bot");

    assert!(s.learn(&[EditPair::new("gutuup", "GitHu", true)], true, false).is_empty(), "the last letter may be missing");
    s.clear_history();
    assert!(s.learned.iter().all(|i| i.state != LearnedState::Waiting));
}

#[test]
fn changing_back_removes_the_rule() {
    let mut s = store();
    s.replace_entries(vec![entry("TaroBird<Telegram")]);
    let back = [EditPair { reverts: true, ..EditPair::new("TaroBird", "Telegram", true) }];
    assert_eq!(s.learn(&back, false, false)[0].state, LearnedState::Undone);
    assert!(s.entries[0].aliases.is_empty());
    assert_eq!(s.entries[0].rejected_aliases, ["Telegram"]);
    assert!(s.learn(&back, false, false).is_empty());
    // Editing the entry by hand keeps the refusal, unless the owner adds the word again.
    let mut edited = s.entries[0].clone();
    edited.note = "x".into();
    s.upsert_entry(edited.clone());
    assert_eq!(s.entries[0].rejected_aliases, ["Telegram"]);
    edited.aliases = vec!["Telegram".into()];
    s.upsert_entry(edited);
    assert!(s.entries[0].rejected_aliases.is_empty());
}

#[test]
fn doubts() {
    let mut s = store();
    let mut odd = entry("tarobird<Telegram");
    odd.aliases.push("terroberg".into());
    odd.history_aliases.push("terroberg".into());
    s.replace_entries(vec![odd, entry("WorkBuddy"), entry("TaroVoice")]);
    s.learn(&[EditPair::new("boat", "Bot", false)], false, false);
    for _ in 0..2 {
        s.append_history(HistoryRecord {
            id: Uuid::new_v4(), timestamp: Utc::now(), active_app_name: String::new(), scene: SceneMode::General,
            raw_text: "打开 walkbunny 和 terrovoice 看看".into(), final_text: String::new(), revised_text: None,
            selected_style: CandidateStyle::Raw, asr_engine_label: String::new(), engine_location: EngineLocation::Local,
            asr_latency_ms: 0, applied_replacements: vec![], applied_edits: vec![],
        });
    }
    let find = |s: &LexiconStore| LexiconDoubt::find(&s.entries, &s.history, &s.learned, words(), true);
    let unfixed = LexiconDoubt::find(&s.entries, &s.history, &s.learned, words(), false);
    assert_eq!(unfixed.len(), find(&s).len() + 1, "what is corrected anyway is no question");
    let found: Vec<_> = find(&s).into_iter().map(|d| (d.from, d.to, d.odd_rule)).collect();
    assert_eq!(found, [
        ("Telegram".into(), "tarobird".into(), true), ("boat".into(), "Bot".into(), false),
        ("walkbunny".into(), "WorkBuddy".into(), false),
    ]);
    s.resolve_doubt(&find(&s)[0], true);
    assert_eq!(s.entries.iter().find(|e| e.term == "tarobird").unwrap().aliases, ["terroberg"]);
    s.resolve_doubt(&find(&s)[0], false);
    s.resolve_doubt(&find(&s)[0], true);
    assert_eq!(s.entries.iter().find(|e| e.term == "WorkBuddy").unwrap().aliases, ["walkbunny"]);
    assert!(find(&s).is_empty());
}

#[test]
fn corrected_typo_replaces_its_source_and_survives_restart() {
    let mut s = store();
    let wrong = [EditPair::new("gutuup", "GitHup", true)];
    s.learn(&wrong, false, false);
    let second = edit_pairs("gutuup", "GitHub", "gutuup", &s.entries, words(), false);
    assert_eq!(second[0].replacing.as_deref(), Some("GitHup"));
    let pairs = edit_pairs("打开 GitHup。", "打开 GitHub。", "打开gutuup", &s.entries, words(), true);
    assert_eq!(pairs[0].replacing.as_deref(), Some("GitHup"));
    assert_eq!(s.learn(&pairs, false, true)[0].to, "GitHub");
    assert!(s.learn(&wrong, false, false).is_empty(), "late model response");
    let loaded = LexiconStore::open(Some(s.data_directory.clone()), false);
    assert_eq!(loaded.recognition_words(), ["GitHub"]);
    assert_eq!(loaded.entries[0].aliases, ["gutuup"]);
    assert_eq!(format("gutuup", &AppSettings::default(), &loaded.entries).primary_text, "GitHub");
    assert!(crate::edit_learning::repair("https://GitHub", "https://GitHup", "https://gutuup", &loaded.entries).is_none());
}

#[test]
fn fixing_one_alias_keeps_other_rules() {
    let mut s = store();
    s.learn(&[EditPair::new("云栖录", "云栖目", true), EditPair::new("云七目", "云栖目", true)], false, false);
    s.entries.push(entry("云栖木"));
    let pairs = edit_pairs("打开云栖目", "打开云栖木", "打开云栖录", &s.entries, words(), false);
    assert_eq!(s.learn(&pairs, false, false)[0].from, "云栖录");
    assert_eq!(s.entries[0].aliases, ["云七目"]);
    assert_eq!(s.entries[1].aliases, ["云栖录"]);
    assert!(s.learn(&pairs, false, false).is_empty());
}

#[test]
fn recover_repeated_case_variants_and_polish() {
    let mut s = store();
    s.replace_entries(vec![entry("tarobird")]);
    let id = s.entries[0].id;
    for from in ["Tro bird", "Taro bird", "unrelated"] {
        s.learn(&[EditPair::new(from, "Tarobird", false)], false, false);
        if from != "unrelated" { s.learned[0].count = 2; }
    }
    s.settings.learn_from_edits = false;
    s.recover_repeated_spellings(words());
    assert!(s.entries[0].aliases.is_empty());
    s.settings.learn_from_edits = true;
    s.recover_repeated_spellings(words());
    s.recover_repeated_spellings(words());
    assert_eq!(s.learned.iter().map(|i| i.count).collect::<Vec<_>>(), [1, 2, 2]);
    assert_eq!(s.learned.iter().filter(|i| i.state == LearnedState::Learned).count(), 2);
    assert_eq!(s.entries[0].id, id);
    assert_eq!(s.entries[0].aliases, ["Taro bird", "Tro bird"]);
    for raw in ["Tro bird.", "Troberg.", "Trober。", "Terobird", "Traobird", "tarobird"] {
        for polish in [None, Some("Traobird"), Some("Taro bird")] {
            let out = ChineseFormatter::format_with_words(raw, SceneMode::Chat, &AppSettings::default(), &s.entries, polish, None, Some(words()));
            assert_eq!(out.primary_text.trim_matches(['.', '。']), "Tarobird", "{raw} {polish:?}");
        }
    }
    s.undo_learned(&[s.learned[1].id]);
    assert_eq!(s.entries[0].term, "tarobird");
}

#[test]
fn retyped_suffix_is_part_of_the_correction() {
    let mut t = EditTracker::default();
    see(&mut t, "GitHup", 1.0);
    assert!(t.adopt("GitHup", "gutuup", Some(6)));
    for (i, text) in ["Git", "GitH", "GitHu", "GitHub"].into_iter().enumerate() {
        see(&mut t, text, i as f64 + 2.0);
    }
    assert_eq!(see(&mut t, "", 6.0), ["GitHub"]);
}

// MARK: - Following the field

fn see(t: &mut EditTracker, text: &str, now: f64) -> Vec<String> {
    t.update(field_units(&text.encode_utf16().collect::<Vec<_>>()), now).into_iter().map(|r| r.kept).collect()
}

fn settle(t: &mut EditTracker, now: f64) -> Vec<String> {
    t.settle(now).into_iter().map(|r| r.kept).collect()
}

#[test]
fn retyping_a_chinese_name_before_send() {
    let mut t = EditTracker::default();
    see(&mut t, "草稿 林陈宇", 0.0);
    assert!(t.adopt("林陈宇", "林陈宇。", Some(6)));
    see(&mut t, "草稿 林", 1.0);
    see(&mut t, "草稿 林辰", 1.1);
    see(&mut t, "草稿 林辰宇", 1.2);
    see(&mut t, "草稿 林辰宇明天", 1.3);
    let results = t.update(vec![], 1.4);
    assert_eq!(results.len(), 1);
    let r = &results[0];
    assert_eq!(r.kept, "林辰宇");
    assert!(r.hasty);
    let pairs = edit_pairs(&r.typed, &r.kept, &r.raw, &[], words(), false);
    let mut s = store();
    assert_eq!(s.learn(&pairs, r.hasty, false)[0].to, "林辰宇");
    let reloaded = LexiconStore::open(Some(s.data_directory.clone()), false);
    let settings = AppSettings::default();
    let ready = ChineseFormatter::prepare_with_words("林晨宇。", &reloaded.entries, &settings, SceneMode::General, 10, false, Some(words()));
    assert_eq!(ready.0, "林辰宇。");
    let out = ChineseFormatter::format_with_words("林晨宇。", SceneMode::General, &settings, &reloaded.entries,
        Some("林陈雨。"), None, Some(words()));
    assert_eq!(out.primary_text, "林辰宇。");
}

#[test]
fn learned_name_respects_user_choices() {
    let mut names = [entry("林辰宇<林陈宇")];
    let mut settings = AppSettings::default();
    assert!(!format("`林晨宇`", &settings, &names).primary_text.contains("林辰宇"));
    assert_eq!(format("林晨宇。", &settings, &names).primary_text, "林辰宇。");
    settings.fix_sound_alikes = false;
    assert_eq!(format("林晨宇。", &settings, &names).primary_text, "林晨宇。");
    settings.fix_sound_alikes = true;
    names[0].rejected_aliases = vec!["林晨宇".into()];
    assert_eq!(format("林晨宇。", &settings, &names).primary_text, "林晨宇。");
    names[0].rejected_aliases.clear();
    names[0].enabled = false;
    assert_eq!(format("林晨宇。", &settings, &names).primary_text, "林晨宇。");
}

#[test]
fn tracker_follows_the_typed_text() {
    let mut t = EditTracker::default();
    see(&mut t, "前面 先看 terroberg 吧 后面", 0.0);
    assert!(t.adopt("先看 terroberg 吧", "raw", Some(17)));
    see(&mut t, "更前面 先看 terroberg 吧 后面", 1.0);
    see(&mut t, "更前面 先看  吧 后面", 2.0);
    see(&mut t, "更前面 先看 TaroBird 吧 后面还有", 3.0);
    assert_eq!(t.settle(5.0), [EditResult {
        typed: "先看 terroberg 吧".into(), raw: "raw".into(), kept: "先看 TaroBird 吧".into(), hasty: false,
    }]);
    assert!(t.settle(6.0).is_empty(), "each change is reported once");
}

#[test]
fn tracker_reports_the_text_before_it_was_sent() {
    let mut t = EditTracker::default();
    see(&mut t, "看 terroberg", 0.0);
    assert!(t.adopt("看 terroberg", "", None));
    see(&mut t, "看 TaroBird", 2.0);
    assert_eq!(see(&mut t, "", 4.0), ["看 TaroBird"]);
    assert!(t.is_empty());

    see(&mut t, "看 terroberg", 10.0);
    assert!(t.adopt("看 terroberg", "", None));
    see(&mut t, "看 TaroBir", 12.0);
    assert!(t.update(Vec::new(), 12.1)[0].hasty);

    see(&mut t, "没改过", 20.0);
    assert!(t.adopt("没改过", "", None));
    assert!(see(&mut t, "", 22.0).is_empty());

    see(&mut t, "看 terroberg", 30.0);
    assert!(t.adopt("看 terroberg", "", None));
    see(&mut t, "看 TaroBird", 32.0);
    assert_eq!(see(&mut t, "Message Claude…", 34.0), ["看 TaroBird"], "a chat box shows its hint again");
    assert!(see(&mut t, "", 36.0).iter().all(|kept| kept == "Message Claude…"));
}

#[test]
fn tracker_handles_two_dictations_and_another_draft() {
    let mut t = EditTracker::default();
    see(&mut t, "一 gutuup。", 0.0);
    assert!(t.adopt("一 gutuup。", "", Some(9)));
    see(&mut t, "一 gutuup。二 opas。", 2.0);
    assert!(t.adopt("二 opas。", "", Some(16)));
    see(&mut t, "一 GitHub。二 opas。", 4.0);
    see(&mut t, "一 GitHub。二 Opus。", 6.0);
    assert_eq!(see(&mut t, "别的聊天里的草稿", 9.0), ["一 GitHub。", "二 Opus。"]);
    assert!(t.is_empty());
}

#[test]
fn tracker_separates_a_correction_from_the_next_dictation() {
    let mut t = EditTracker::default();
    see(&mut t, "先看 terroberg 的问题", 0.0);
    assert!(t.adopt("先看 terroberg 的问题", "", Some(16)));
    see(&mut t, "先看 TaroBird 的问题。再看 opas", 3.0);
    assert!(t.adopt("。再看 opas", "", Some(23)));
    assert_eq!(settle(&mut t, 5.0), ["先看 TaroBird 的问题"]);
    see(&mut t, "先看 TaroBird 的问题。再看 Opus", 6.0);
    assert_eq!(settle(&mut t, 8.0), ["。再看 Opus"]);
}

#[test]
fn tracker_follows_a_text_dictated_over_another() {
    for second in ["实验负责设计。", "你去问实验吧。", "看下日程吧。"] {
        let mut t = EditTracker::default();
        see(&mut t, "你去问苏木吧。", 0.0);
        assert!(t.adopt("你去问苏木吧。", "", Some(7)));
        see(&mut t, second, 3.0);
        assert!(t.adopt(second, "", Some(second.chars().count())), "{second}");
        assert!(t.settle(4.0).is_empty(), "saying it again is no correction");
        let fixed = second.replace("实验", "时砚").replace("日程", "日成");
        see(&mut t, &fixed, 5.0);
        let out: Vec<_> = t.settle(6.0).into_iter().map(|r| (r.typed, r.kept)).collect();
        assert_eq!(out, [(second.to_owned(), fixed)]);
    }
    let mut same = EditTracker::default();
    see(&mut same, "好的。", 0.0);
    assert!(same.adopt("好的。", "", Some(3)));
    assert!(!same.adopt("好的。", "", Some(3)), "the second one has not arrived yet");
    see(&mut same, "好的。好的。", 1.0);
    assert!(same.adopt("好的。", "", Some(6)));
}

#[test]
fn tracker_needs_an_unambiguous_place() {
    let mut t = EditTracker::default();
    see(&mut t, "好 好", 0.0);
    assert!(!t.adopt("好", "", None));
    assert!(!t.adopt("不在里面", "", Some(3)));
    assert!(t.adopt("好", "", Some(3)));
}

#[test]
fn tracker_reads_windows_line_ends() {
    let mut t = EditTracker::default();
    see(&mut t, "前\r\n先看 terroberg\r\n再说\r", 0.0);
    assert!(t.adopt("先看 terroberg\n再说", "", None));
    see(&mut t, "前\r\n先看\u{a0}TaroBird\r\n再说\r", 2.0);
    assert_eq!(settle(&mut t, 3.0), ["先看 TaroBird\n再说"]);
}

/// Random edits never panic, and text outside our stretch is never reported.
#[test]
fn tracker_survives_random_edits() {
    let mut seed = 7u64;
    let mut random = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    for _ in 0..3_000 {
        let mut t = EditTracker::default();
        let mut text: Vec<char> = "私密前文 先看 terroberg 吧 私密后文".chars().collect();
        see(&mut t, &text.iter().collect::<String>(), 0.0);
        assert!(t.adopt("先看 terroberg 吧", "", Some(19)));
        for step in 1..12 {
            let (a, n) = (random(text.len() + 1), random(6));
            let b = (a + n).min(text.len());
            let new: Vec<char> = "Taro 吧😀\n先看".chars().skip(random(9)).take(random(5)).collect();
            text.splice(a..b, new);
            let now = step as f64;
            see(&mut t, &text.iter().collect::<String>(), now);
            t.settle(now + 0.5);
            if random(5) == 0 {
                t.adopt("先看", "", Some(random(30)));
            }
        }
    }
}

#[test]
fn undo_learning_keeps_a_recreated_word() {
    let mut s = store();
    let news = s.learn(&[EditPair::new("terroberg", "TaroBird", true)], false, false);
    s.delete_entry(s.entries[0].id);
    let mut new = LexiconEntry::new("TaroBird");
    new.pinned = true;
    new.note = "manual".into();
    let id = new.id;
    s.upsert_entry(new);
    assert_eq!(s.entries[0].id, id);
    s.undo_learned(&[news[0].id]);
    assert!(
        s.entries.iter().any(|e| e.id == id),
        "different manually created UUID removed"
    );
}
#[test]
fn manual_undo_preserves_subsequent_learning() {
    let mut s = store();
    let mut prior = s.snapshot_entries("manual");
    s.upsert_entry(LexiconEntry::new("manual"));
    prior.finish(&s);
    let _ = s.learn(&[EditPair::new("terroberg", "TaroBird", true)], false, false);
    assert!(s.entries.iter().any(|e| e.term == "TaroBird"));
    assert!(s.restore_snapshot(prior));
    assert!(!s.entries.iter().any(|e| e.term == "manual"));
    assert!(
        s.entries.iter().any(|e| e.term == "TaroBird"),
        "new word lost after undo"
    );
}
#[test]
fn renaming_into_an_existing_word_merges_entries() {
    let mut s = store();
    let mut a = LexiconEntry::new("original");
    let b = LexiconEntry::new("target");
    s.upsert_entry(a.clone());
    s.upsert_entry(b);
    a.term = "target".into();
    s.upsert_entry(a);
    assert_eq!(s.entries.iter().filter(|e| e.term == "target").count(), 1);
}
#[test]
fn failed_write_reports_no_new_learning() {
    let mut s = store();
    std::fs::write(s.data_directory.join("lexicon.json"), b"[invalid").unwrap();
    s = LexiconStore::open(Some(s.data_directory.clone()), false);
    assert!(s.unreadable_files.contains("lexicon.json"));
    let news = s.learn(&[EditPair::new("terroberg", "TaroBird", true)], false, false);
    assert!(s.entries.is_empty());
    assert!(s.last_persistence_error.is_some());
    assert!(news.is_empty(), "reported a learned word after failed write");
}

#[test]
fn json_round_trip_preserves_correction_metadata() {
    let mut a = store();
    a.replace_entries(vec![entry("时砚~实验"), entry("AGY<HY"), entry("云栖木!云栖录")]);
    let data = a.export_json().unwrap();
    assert!(data.contains("实验") && data.contains("HY") && data.contains("云栖录"));
    let mut b = store();
    b.import_json(&data).unwrap();
    assert_eq!(b.entries.len(), 3);
    assert!(
        b.entries.iter().any(|e| e.heard_as == ["实验"])
            && b.entries.iter().any(|e| e.history_aliases == ["HY"])
            && b.entries.iter().any(|e| e.rejected_aliases == ["云栖录"]),
        "learning metadata lost"
    );
}

#[test]
fn metadata_merges_into_an_existing_alias_once() {
    let mut a = store();
    a.replace_entries(vec![entry("AGY<HY")]);
    let data = a.export_json().unwrap();
    let mut b = store();
    let mut existing = entry("AGY<HY");
    existing.history_aliases.clear();
    b.replace_entries(vec![existing]);
    b.import_json(&data).unwrap();
    b.import_json(&data).unwrap();
    assert_eq!(b.entries[0].history_aliases, ["HY"]);
}

#[test]
fn failed_learning_log_does_not_leave_a_rule_on_disk() {
    let mut s = store();
    s.unreadable_files.insert("learned.json".into());
    assert!(s
        .learn(&[EditPair::new("terroberg", "TaroBird", true)], false, false)
        .is_empty());
    assert!(s.last_persistence_error.is_some());
    assert!(LexiconStore::open(Some(s.data_directory.clone()), false)
        .entries
        .is_empty());
}

#[test]
fn undo_added_word_ignores_usage_and_keeps_new_rules() {
    for relearn in [false, true] {
        let mut s = store();
        let mut snap = s.snapshot_entries("add");
        s.upsert_entry(entry("TaroBird<original"));
        snap.finish(&s);
        s.record_usage("TaroBird");
        if relearn {
            s.learn(&[EditPair::new("terroberg", "TaroBird", true)], false, false);
        }
        assert!(s.restore_snapshot(snap));
        if relearn {
            assert_eq!(s.entries[0].aliases, ["terroberg"]);
        } else {
            assert!(s.entries.is_empty());
        }
    }
}

#[test]
fn undo_deleted_word_keeps_the_relearned_alias() {
    let mut s = store();
    let mut original = entry("TaroBird<original");
    original.pinned = true;
    original.note = "manual".into();
    let id = original.id;
    s.upsert_entry(original);
    let mut snap = s.snapshot_entries("delete");
    s.delete_entry(id);
    snap.finish(&s);
    let news = s.learn(&[EditPair::new("terroberg", "TaroBird", true)], false, false);
    assert!(s.restore_snapshot(snap));
    assert_eq!(s.entries.len(), 1);
    assert_eq!(s.entries[0].id, id);
    assert!(s.entries[0].pinned);
    assert_eq!(s.entries[0].note, "manual");
    assert!(s.entries[0].aliases.contains(&"terroberg".into()));
    s.undo_learned(&[news[0].id]);
    assert_eq!(s.entries[0].aliases, ["original"]);
}

#[test]
fn window_context_shared_cases() {
    #[derive(Deserialize)]
    struct Row {
        text: String, terms: Vec<String>, expected: String,
        #[serde(default)] preceding: String,
        #[serde(default)] title: String,
        #[serde(default)] visible: String,
        ai: Option<String>,
    }
    let cases: Vec<Row> = serde_json::from_str(include_str!("../../../../eval/window_context_cases.json")).unwrap();
    let cfg = AppSettings { use_window_context: true, ..Default::default() };
    let mut failures = Vec::new();
    for (i, row) in cases.into_iter().enumerate() {
        let entries: Vec<_> = row.terms.iter().map(|s| entry(s)).collect();
        let context = SpellingContext::new(&entries, &row.preceding, &row.title, &row.visible);
        let out = ChineseFormatter::format_inner(&row.text, SceneMode::General, &cfg, &entries,
            row.ai.as_deref(), None, Some(words()), &context);
        let replay = ChineseFormatter::recompute_text(&row.text, &out.edits, &cfg, SceneMode::General);
        if out.primary_text != row.expected || replay != out.primary_text {
            failures.push((i + 1, row.text, row.expected, out.primary_text, replay));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn window_context_defaults_on_and_respects_saved_preference() {
    assert!(AppSettings::default().use_window_context);
    let older: AppSettings = serde_json::from_str(r#"{"fixSoundAlikes":false}"#).unwrap();
    assert!(older.use_window_context);
    assert!(!older.fix_sound_alikes);
    for enabled in [false, true] {
        let data = serde_json::json!({ "useWindowContext": enabled });
        let saved: AppSettings = serde_json::from_value(data).unwrap();
        assert_eq!(saved.use_window_context, enabled);
        let reloaded: AppSettings = serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap();
        assert_eq!(reloaded.use_window_context, enabled);
    }
}

#[test]
fn window_context_is_optional_and_never_enters_model_input() {
    let entries = [entry("林辰宇<林陈宇"), entry("林晨雨<林臣雨")];
    let raw = "给林晨宇。";
    let context = SpellingContext::new(&entries, "林晨雨", "", "");
    let mut cfg: AppSettings = serde_json::from_str("{}").unwrap();
    let format = |cfg: &AppSettings, scene, action| {
        ChineseFormatter::format_inner(raw, scene, cfg, &entries, None, action, Some(words()), &context)
    };
    let model = |cfg: &AppSettings| {
        ChineseFormatter::prepare_with_words(raw, &entries, cfg, SceneMode::General, 10, true, Some(words()))
    };
    cfg.use_window_context = false;
    let before = model(&cfg);
    assert_eq!(format(&cfg, SceneMode::General, None).primary_text, raw);
    cfg.use_window_context = true;
    let mut out = format(&cfg, SceneMode::General, None);
    assert_eq!(out.primary_text, "给林晨雨。");
    out.edits.iter_mut().find(|e| e.kind == EditKind::AliasCorrection).unwrap().applied = false;
    assert_eq!(ChineseFormatter::recompute_text(raw, &out.edits, &cfg, SceneMode::General), raw);
    assert_eq!(before, model(&cfg));
    assert_eq!(format(&cfg, SceneMode::Coding, None).primary_text, raw);
    assert_eq!(format(&cfg, SceneMode::General, Some(DictationAction::Translate(TranslationLanguage::English))).primary_text, raw);
    cfg.fix_sound_alikes = false;
    assert_eq!(format(&cfg, SceneMode::General, None).primary_text, raw);
    assert!(SpellingContext::new(&entries, &format!("林辰宇{}", "甲".repeat(240)), "", "").is_empty());
    assert!(SpellingContext::new(&entries, "未收录", "", "林陈宇").is_empty());
}

#[tokio::test]
async fn window_context_is_per_recording_and_never_serialized() {
    use std::sync::{Arc, Mutex};
    let mut s = store();
    s.settings.use_window_context = true;
    s.settings.private_app_bundle_ids = vec!["test-private.exe".into()];
    s.replace_entries(vec![entry("林辰宇<林陈宇"), entry("林晨雨<林臣雨")]);
    let context = SpellingContext::new(&s.entries, "林晨雨", "", "");
    let pipeline = DictationPipeline::new(Arc::new(Mutex::new(s)), None);
    let options = || RuleSessionOptions { spelling_context: context.clone(), ..Default::default() };
    let mut req = ProcessTextRequest::new("给林晨宇。");
    req.active_bundle_id = "test-editor.exe".into();
    let first = pipeline.build_rule_session(req.clone(), options()).await;
    assert!(!first.spelling_context.is_empty());
    assert!(serde_json::to_value(&first).unwrap().get("spellingContext").is_none());
    let rebuilt = pipeline.rebuild_session(&first, SceneMode::General).await;
    assert_eq!(rebuilt.spelling_context, first.spelling_context);
    assert!(pipeline.build_rule_session(req.clone(), Default::default()).await.spelling_context.is_empty());
    req.target = Some(FocusTarget::new(2, "TEST-PRIVATE.EXE", "Editor"));
    let hidden = pipeline.build_rule_session(req, options()).await;
    assert!(hidden.is_private_app && hidden.spelling_context.is_empty());
    pipeline.store().lock().unwrap().settings.use_window_context = false;
    assert!(pipeline.rebuild_session(&first, SceneMode::General).await.spelling_context.is_empty());
}
