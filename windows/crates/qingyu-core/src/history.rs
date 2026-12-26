use crate::diff::{DiffSegmentKind, TextDiff};
use crate::models::{LexiconCategory, LexiconEntry};
use crate::pinyin::PinyinHelper;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Correction {
    pub from: String,
    pub to: String,
}

impl Correction {
    pub fn appears_in_transcript(&self, text: &str) -> bool {
        !crate::formatter::find_alias_matches(text, &self.from, &[]).is_empty()
    }

    fn is_brand(old: &str, new: &str) -> bool {
        if !(2..=32).contains(&new.len()) || !new.bytes().all(|b| b.is_ascii_alphabetic())
            || old.chars().count() > 48 { return false; }
        let compact: String = old.chars().filter(|c| !" .-·".contains(*c)).collect();
        if compact.eq_ignore_ascii_case(new) { return true; }
        let n = compact.bytes().take_while(u8::is_ascii_alphabetic).count();
        let suffix = &compact[n..];
        n >= 2 && n < new.len() && new[..n].eq_ignore_ascii_case(&compact[..n])
            && (1..=4).contains(&suffix.chars().count()) && PinyinHelper::is_pure_cjk(suffix)
            && crate::formatter::ChineseFormatter::number_or_negation_risk(old, new).is_none()
    }

    pub fn review(record: &crate::models::HistoryRecord, draft: &str, entries: &[LexiconEntry]) -> Vec<Self> {
        Self::review_with_learning(record, draft, entries, &[])
    }

    pub fn review_with_learning(record: &crate::models::HistoryRecord, draft: &str,
        entries: &[LexiconEntry], learned: &[crate::LearnedCorrection]) -> Vec<Self> {
        let replay = record.revised_text.is_some() && draft == record.display_text();
        let before = if replay { &record.final_text } else { record.display_text() };
        if let Some(pair) = crate::edit_learning::repair(before, draft, &record.raw_text, entries) {
            return vec![Self { from: pair.from, to: pair.to }];
        }
        let mut pairs = Self::suggestions(before, draft);
        if !pairs.is_empty() && record.raw_text != before {
            for pair in Self::suggestions(&record.raw_text, draft) {
                if pair.from.len() < pair.to.len() && pair.to.to_ascii_lowercase().starts_with(&pair.from.to_ascii_lowercase()) {
                    continue;
                }
                if pairs.iter().any(|p| p.to == pair.to) && !pairs.iter().any(|p| p.from.eq_ignore_ascii_case(&pair.from)) {
                    pairs.push(pair);
                }
            }
        }
        if replay {
            // An existing full alias can still be shadowed by a longer fragment.
            pairs.retain(|p| !entries.iter().any(|e| e.term == p.to
                && e.history_aliases.iter().any(|a| a.eq_ignore_ascii_case(&p.from)))
                || p.fragment_ids(record, draft, entries, learned).is_some());
        }
        pairs
    }

    pub fn suggestions(before: &str, after: &str) -> Vec<Self> {
        let (mut left, mut removed, mut added) = (String::new(), String::new(), String::new());
        let mut pairs = Vec::new();
        let mut parts = TextDiff::diff(before, after);
        let mut joined = false;
        if before.split_whitespace().count() > 1 && !Self::is_brand(before, after)
            && !parts.iter().any(|part| {
                part.kind == DiffSegmentKind::Unchanged
                    && part.text.chars().any(char::is_alphabetic)
            })
        {
            return Vec::new();
        }
        parts.push(crate::diff::DiffSegment::new(
            "",
            DiffSegmentKind::Unchanged,
        ));
        for (i, part) in parts.iter().enumerate() {
            match part.kind {
                DiffSegmentKind::Deleted => removed.push_str(&part.text),
                DiffSegmentKind::Inserted => added.push_str(&part.text),
                DiffSegmentKind::Unchanged => {
                    if crate::edit_learning::single_name(&removed, &added, &part.text, &parts[i + 1..], true) {
                        removed.push_str(&part.text);
                        added.push_str(&part.text);
                        joined = true;
                        continue;
                    }
                    // Don't split one mixed-script correction at a shared space.
                    if (!removed.is_empty() || !added.is_empty())
                        && part.text.chars().all(|c| " .-·".contains(c))
                        && i + 1 < parts.len() {
                        let single = i + 2 == parts.len() || parts[i + 2].kind == DiffSegmentKind::Unchanged;
                        if (single || removed.is_empty() || added.is_empty())
                            && [&removed, &added, &parts[i + 1].text].iter()
                                .any(|s| s.bytes().any(|b| b.is_ascii_alphabetic())) {
                            removed.push_str(&part.text);
                            added.push_str(&part.text);
                            continue;
                        }
                    }
                    let next = if joined {
                        joined = false;
                        Some(Self { from: removed.clone(), to: added.clone() })
                    } else {
                        Self::phrase(&left, removed.trim(), added.trim(), &part.text)
                    };
                    if let Some(pair) = next {
                        if !pairs.contains(&pair) {
                            pairs.push(pair);
                        }
                    }
                    left = part.text.clone();
                    removed.clear();
                    added.clear();
                }
            }
        }
        pairs
            .iter()
            .filter(|pair| {
                !pairs
                    .iter()
                    .any(|other| other.from.eq_ignore_ascii_case(&pair.from) && other.to != pair.to)
            })
            .cloned()
            .collect()
    }

    fn phrase(left: &str, old: &str, new: &str, right: &str) -> Option<Self> {
        if old.is_empty() || new.is_empty() || old == new {
            return None;
        }
        let latin =
            |s: &str| (2..=32).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphabetic());
        if (latin(old) && latin(new)) || Self::is_brand(old, new) {
            return Some(Self {
                from: old.into(),
                to: new.into(),
            });
        }
        if !PinyinHelper::is_pure_cjk(old) || !PinyinHelper::is_pure_cjk(new) {
            return None;
        }
        let (a, b) = (old.chars().count(), new.chars().count());
        if a.max(b) > 4 {
            return None;
        }
        let stem: String = left.trim_end().chars().rev().take_while(|c| c.is_ascii_alphabetic()).collect();
        if latin(&stem) && a.min(b) == 1 && a != b {
            let name: String = stem.chars().rev().collect();
            return Some(Self { from: format!("{name} {old}"), to: format!("{name} {new}") });
        }
        if let Some((from, to)) = crate::edit_learning::whole_words(old, new, left, right) {
            return Some(Self { from, to });
        }
        // Match a short phrase around a changed character, with preference for the following word.
        let room = 4 - a.min(b);
        let following: String = right
            .chars()
            .take(4)
            .take_while(|c| PinyinHelper::is_cjk_char(*c))
            .collect();
        let tail: String = following.chars().skip(2).collect();
        let ends_word = tail.starts_with("一下")
            || tail
                .chars()
                .next()
                .is_some_and(|ch| "了的着过吧吗呢啊呀在和就都要也再".contains(ch));
        let suffix_size =
            if ends_word && room == 3 && left.chars().last().is_some_and(PinyinHelper::is_cjk_char)
            {
                2
            } else if room == 2 && following.chars().count() == 3 && !ends_word {
                3
            } else {
                room
            };
        let suffix: String = following.chars().take(suffix_size).collect();
        let left_rev: String = left
            .chars()
            .rev()
            .take(if suffix.chars().count() == 1 { 0 } else { room.saturating_sub(suffix.chars().count()) })
            .take_while(|c| PinyinHelper::is_cjk_char(*c) && !"在做请把用是了的要再和".contains(*c))
            .collect();
        let prefix: String = left_rev.chars().rev().collect();
        if prefix.is_empty() && suffix.is_empty() && (a.min(b) < 2 || a.max(b) > 2) {
            return None;
        }
        Some(Self {
            from: format!("{prefix}{old}{suffix}"),
            to: format!("{prefix}{new}{suffix}"),
        })
    }

    // A longer verb + surname fragment used to beat the whole name. Only
    // consolidate both halves when the owner re-saves that exact revision.
    pub(crate) fn fragment_ids(&self, record: &crate::HistoryRecord, draft: &str,
        entries: &[LexiconEntry], learned: &[crate::LearnedCorrection]) -> Option<[uuid::Uuid; 2]> {
        if record.revised_text.as_deref() != Some(draft) || self.from.chars().count() != 3
            || self.to.chars().count() != 3 || !PinyinHelper::is_pure_cjk(&self.from)
            || !PinyinHelper::is_pure_cjk(&self.to) { return None; }
        let a: Vec<_> = self.from.chars().collect();
        let b: Vec<_> = self.to.chars().collect();
        if a[0] == b[0] || a[1] != b[1] || a[2] == b[2] { return None; }
        if !entries.iter().any(|e| e.term == self.to && e.enabled && e.aliases.contains(&self.from)
            && e.history_aliases.contains(&self.from) && !e.rejected_aliases.contains(&self.from)) {
            return None;
        }
        let unmodified = |e: &LexiconEntry| e.enabled && !e.pinned && e.category == LexiconCategory::Custom
            && e.note.is_empty() && e.aliases.len() == 1 && e.aliases == e.history_aliases
            && e.rejected_aliases.is_empty() && e.heard_as.is_empty()
            && !learned.iter().any(|p| p.entry_id == Some(e.id) || (p.to == e.term && e.aliases.contains(&p.from)));
        let old_end: String = a[1..].iter().collect();
        let end: String = b[1..].iter().collect();
        let second: Vec<_> = entries.iter().filter(|e| e.term == end && e.aliases.first() == Some(&old_end)
            && unmodified(e)).map(|e| e.id).collect();
        if second.len() != 1 { return None; }
        let start: String = a[..2].iter().collect();
        let first: Vec<_> = entries.iter().filter(|e| {
            let Some(left) = e.aliases.first().and_then(|alias| alias.strip_suffix(&start)) else { return false };
            left.chars().count() <= 2 && unmodified(e) && e.term == format!("{left}{}{}", b[0], b[1])
                && record.final_text.contains(&format!("{left}{}", self.from))
                && draft.contains(&format!("{left}{}", self.to))
        }).map(|e| e.id).collect();
        if first.len() != 1 || first[0] == second[0] { return None; }
        Some([first[0], second[0]])
    }

    pub(crate) fn can_refine(entry: &LexiconEntry) -> bool {
        entry.category == LexiconCategory::Custom && if entry.aliases.is_empty() {
            !entry.pinned && entry.note.is_empty() && entry.heard_as.is_empty()
        } else {
            entry.aliases.iter().all(|a| entry.history_aliases.contains(a))
                && entry.history_aliases.iter().all(|a| entry.aliases.contains(a))
        }
    }

    pub(crate) fn teach(&self, entries: &mut Vec<LexiconEntry>) -> bool {
        for e in entries
            .iter()
            .filter(|e| !e.term.eq_ignore_ascii_case(&self.to))
        {
            if e.term.eq_ignore_ascii_case(&self.from)
                || e.aliases
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(&self.from) || a.eq_ignore_ascii_case(&self.to))
            {
                return false;
            }
        }
        if let Some(e) = entries
            .iter_mut()
            .find(|e| e.term.eq_ignore_ascii_case(&self.to))
        {
            if !e.enabled { return false; }
            let renamed = e.term != self.to;
            if renamed {
                if !Self::can_refine(e) { return false; }
                e.term.clone_from(&self.to);
                e.aliases.retain(|a| a != &self.to);
                e.history_aliases.retain(|a| a != &self.to);
            }
            let alias = e
                .aliases
                .iter()
                .find(|a| a.eq_ignore_ascii_case(&self.from))
                .unwrap_or(&self.from)
                .clone();
            if e.history_aliases.contains(&alias) || alias == self.to {
                return renamed;
            }
            if !e.aliases.contains(&alias) {
                e.aliases.push(alias.clone());
            }
            e.history_aliases.push(alias);
        } else {
            let mut e = LexiconEntry::new(&self.to);
            e.category = LexiconCategory::Custom;
            e.aliases.push(self.from.clone());
            e.history_aliases.push(self.from.clone());
            entries.insert(0, e);
        }
        true
    }
}
