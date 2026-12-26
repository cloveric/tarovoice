use chrono::Utc;
use qingyu_core::{
    history::Correction, CandidateStyle, ChineseFormatter, CommonWords, EngineLocation,
    HistoryRecord, LexiconStore, SceneMode,
};
use uuid::Uuid;

// Use a separate process so the shared word list does not affect tests of the CLI without it.
#[test]
fn history_learns_whole_names_across_unchanged_characters() {
    CommonWords::install(include_bytes!(
        "../../../../Sources/QingYuApp/Resources/common-words.txt"
    ));
    for (left, old, right) in [
        ("", "时任者", "。"),
        ("发给", "时任者", "。"),
        ("今天是", "时任哲", "负责这个项目。"),
    ] {
        let id = Uuid::new_v4();
        let dir = std::env::temp_dir().join(format!("history-names-{id}"));
        let mut store = LexiconStore::open(Some(dir.clone()), false);
        let before = format!("{left}{old}{right}");
        let after = format!("{left}方任哲{right}");
        let record = HistoryRecord {
            id,
            revised_text: None,
            timestamp: Utc::now(),
            active_app_name: "Test".into(),
            scene: SceneMode::General,
            raw_text: before.clone(),
            final_text: before.clone(),
            selected_style: CandidateStyle::Raw,
            asr_engine_label: "stub".into(),
            engine_location: EngineLocation::Local,
            asr_latency_ms: 1,
            applied_replacements: vec![],
            applied_edits: vec![],
        };
        let pairs = Correction::review(&record, &after, &[]);
        assert!(store.append_history(record));
        assert_eq!(
            pairs,
            [Correction {
                from: old.into(),
                to: "方任哲".into()
            }]
        );
        assert_eq!(store.revise_history(id, &after, &pairs), Some(1));
        let loaded = LexiconStore::open(Some(dir.clone()), false);
        for raw in [
            before,
            format!("请通知{old}。"),
            format!("{old}。"),
            "时任经理负责项目。".into(),
            "没有任者这个词。".into(),
        ] {
            for reply in [None, Some(raw.as_str())] {
                let result = ChineseFormatter::format(
                    &raw,
                    SceneMode::General,
                    &loaded.settings,
                    &loaded.entries,
                    reply,
                );
                assert_eq!(result.primary_text, raw.replace(old, "方任哲"));
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
    let both = Correction::suggestions("发给时任者，再通知 HY。", "发给方任哲，再通知 AGY。");
    assert_eq!(
        both.iter().map(|p| p.from.as_str()).collect::<Vec<_>>(),
        ["时任者", "HY"]
    );
    assert!(!Correction::suggestions("甲和乙", "假和已")
        .iter()
        .any(|p| p.from == "甲和乙"));
}

#[test]
fn resaving_a_split_name_only_consolidates_the_original_fragments() {
    use qingyu_core::{LexiconCategory, LexiconEntry};
    CommonWords::install(include_bytes!(
        "../../../../Sources/QingYuApp/Resources/common-words.txt"
    ));
    for (pinned, already_learned) in [(true, false), (false, false), (false, true)] {
        let id = Uuid::new_v4();
        let dir = std::env::temp_dir().join(format!("history-fragments-{id}"));
        let mut store = LexiconStore::open(Some(dir.clone()), false);
        let before = "发给时任者。";
        let after = "发给方任哲。";
        let record = HistoryRecord {
            id,
            revised_text: Some(after.into()),
            timestamp: Utc::now(),
            active_app_name: "Test".into(),
            scene: SceneMode::General,
            raw_text: before.into(),
            final_text: before.into(),
            selected_style: CandidateStyle::Raw,
            asr_engine_label: "stub".into(),
            engine_location: EngineLocation::Local,
            asr_latency_ms: 1,
            applied_replacements: vec![],
            applied_edits: vec![],
        };
        let mut legacy: Vec<_> = [("发给时任", "发给方任"), ("任者", "任哲")]
            .into_iter()
            .map(|(alias, term)| {
                let mut e = LexiconEntry::new(term);
                e.category = LexiconCategory::Custom;
                e.aliases = vec![alias.into()];
                e.history_aliases = e.aliases.clone();
                e
            })
            .collect();
        legacy[0].pinned = pinned;
        if already_learned {
            let mut full = LexiconEntry::new("方任哲");
            full.category = LexiconCategory::Custom;
            full.aliases = vec!["时任者".into()];
            full.history_aliases = full.aliases.clone();
            legacy.push(full);
            for i in 0..3 {
                let mut protected = legacy.clone();
                match i {
                    0 => protected[i].pinned = true,
                    1 => protected[i].note = "Edited".into(),
                    _ => protected[i].enabled = false,
                }
                assert!(Correction::review(&record, after, &protected).is_empty());
            }
        }
        store.replace_entries(legacy.clone());
        let pairs = Correction::review(&record, after, &legacy);
        assert!(store.append_history(record));
        assert_eq!(
            pairs,
            [Correction {
                from: "时任者".into(),
                to: "方任哲".into()
            }]
        );
        assert_eq!(store.revise_history(id, after, &[]), Some(0));
        assert_eq!(store.entries, legacy);
        assert_eq!(store.revise_history(id, after, &pairs), Some(1));
        let loaded = LexiconStore::open(Some(dir.clone()), false);
        if pinned {
            assert!(legacy.iter().all(|e| loaded.entries.contains(e)));
        } else {
            assert_eq!(loaded.entries.len(), 1);
            assert!(Correction::review(&loaded.history[0], after, &loaded.entries).is_empty());
            if already_learned {
                assert_eq!(loaded.entries.first(), legacy.last());
            }
            let raw = "发给时任者。发给时任秘书。";
            let result = ChineseFormatter::format(
                raw,
                SceneMode::General,
                &loaded.settings,
                &loaded.entries,
                Some(raw),
            );
            assert_eq!(result.primary_text, "发给方任哲。发给时任秘书。");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
