//! One recording's local evidence. Discard all window text after intersecting
//! it with existing canonical dictionary spellings. No ASR or model hints here.
use crate::formatter::{common_surnames, PERSON_TITLES};
use crate::{sound_alike, ChineseFormatter, CommonWords, LexiconCategory, LexiconEntry, PinyinHelper, TextEditItem};
use std::collections::HashMap;

#[derive(Default, Clone, PartialEq, Eq)]
pub struct SpellingContext(HashMap<String, u8>);

impl std::fmt::Debug for SpellingContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpellingContext").field("matches", &self.0.len()).finish()
    }
}

impl SpellingContext {
    pub fn new(entries: &[LexiconEntry], preceding: &str, title: &str, visible: &str) -> Self {
        Self::from_terms(entries.iter().filter(|e| e.enabled).map(|e| e.term.as_str()), preceding, title, visible)
    }

    pub fn from_terms<'a>(terms: impl Iterator<Item = &'a str>, preceding: &str, title: &str, visible: &str) -> Self {
        let mut found = HashMap::new();
        let mut index = |text: &str, priority| {
            for word in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                if (5..=32).contains(&word.len()) {
                    found.insert(word.to_ascii_lowercase(), priority);
                }
            }
            for chars in text.split(|c| !PinyinHelper::is_cjk_char(c)) {
                for part in chars.chars().collect::<Vec<_>>().windows(3) {
                    found.insert(part.iter().collect::<String>(), priority);
                }
            }
        };
        let start = preceding.char_indices().rev().nth(239).map_or(0, |(i, _)| i);
        index(&visible.chars().take(1536).collect::<String>(), 1);
        index(&title.chars().take(128).collect::<String>(), 2);
        index(&preceding[start..], 3);
        let mut context = Self::default();
        if !found.is_empty() {
            for term in terms.filter(|term| (5..=32).contains(&term.len())) {
                if let Some(&level) = found.get(&term.to_ascii_lowercase()) {
                    context.0.insert(term.to_owned(), level);
                }
            }
        }
        context
    }

    pub fn is_empty(&self) -> bool { self.0.is_empty() }

    pub(crate) fn rank(&self, term: &str) -> u8 { self.0.get(term).copied().unwrap_or(0) }

    // Prefer a homophone to a weaker near miss, then caret > title > visible text.
    // Equally well supported people are not a reason to guess.
    pub(crate) fn name_edits(
        &self, text: &str, entries: &[LexiconEntry], words: &CommonWords, names: &[(usize, usize)],
        taken: &mut Vec<(usize, usize)>,
    ) -> Vec<TextEditItem> {
        let mut result = Vec::new();
        if self.is_empty() || text.len() > 3072 { return result; }
        let active: Vec<_> = entries.iter().filter(|e| {
            e.enabled && self.rank(&e.term) > 0 && e.term.chars().count() == 3
                && PinyinHelper::is_pure_cjk(&e.term) && e.term.starts_with(|c| common_surnames().contains(&c))
                && (e.category == LexiconCategory::PeopleBrand || sound_alike::owned(e))
        }).collect();
        if active.is_empty() { return result; }
        let mut spans = names.to_vec();
        for prefix in ["联系", "通知", "转交", "谢谢", "我是"] {
            for (i, _) in text.match_indices(prefix) {
                let start = i + prefix.len();
                let end = text[start..].char_indices().nth(3).map_or(text.len(), |(i, _)| start + i);
                spans.push((start, end));
            }
        }
        // A non-surname spelling needs a homophone of an actual correction.
        if active.iter().any(|e| self.rank(&e.term) >= 2 && !e.history_aliases.is_empty()) {
            let alone = text.trim_matches(|c: char| c.is_whitespace() || ".,!?。，！？".contains(c));
            if alone.chars().count() == 3 {
                if let Some(a) = text.find(alone) { spans.push((a, a + alone.len())); }
            }
            for (i, c) in text.match_indices(|c| "给请让找由是叫问".contains(c)) {
                let a = i + c.len();
                if text[a..].starts_with(|ch| common_surnames().contains(&ch)) { continue; }
                let b = text[a..].char_indices().nth(3).map_or(text.len(), |(j, _)| a + j);
                spans.push((a, b));
            }
        }
        for (a, b) in spans {
            if taken.iter().any(|&(s, e)| s < b && a < e) { continue; }
            let heard = &text[a..b];
            if heard.chars().count() != 3 || !PinyinHelper::is_pure_cjk(heard)
                || words.contains(heard)
                || PERSON_TITLES.contains(&heard.chars().skip(1).collect::<String>().as_str())
                || heard.strip_suffix('者').is_some_and(|stem| words.contains(stem))
                || entries.iter().any(|e| e.enabled && (e.term == heard
                    || e.aliases.iter().chain(&e.heard_as).any(|s| s == heard))) { continue; }
            let surname = heard.starts_with(|c| common_surnames().contains(&c));
            let sounds = PinyinHelper::analyze(heard).syllables;
            if sounds.len() != 3 { continue; }
            let mut best = None;
            let mut top = 0;
            for &e in &active {
                let target = PinyinHelper::analyze(&e.term).syllables;
                if target.len() != 3 || e.rejected_aliases.iter().any(|s| s == heard) { continue; }
                let priority = self.rank(&e.term);
                if surname {
                    if sounds[0] != target[0] || sounds[2] != target[2] { continue; }
                } else if priority < 2 || !e.history_aliases.iter().any(|s| {
                    sound_alike::one_homophone(heard, s) && e.aliases.contains(s)
                        && sound_alike::plausible(s, &e.term, false)
                }) { continue; }
                if ChineseFormatter::number_or_negation_risk(heard, &e.term).is_some() { continue; }
                let exact = !surname || sounds[1] == target[1];
                // Different middle syllable only for a taught name, a misspelled
                // homophonous surname, and an identical written last character.
                if !exact && (priority < 2 || heard.chars().next() == e.term.chars().next()
                    || heard.chars().last() != e.term.chars().last()
                    || !sounds[1].ends_with('n') || !target[1].ends_with('n')
                    || !e.history_aliases.iter().any(|s| e.aliases.contains(s))) { continue; }
                let score = priority + if exact { 3 } else { 0 };
                if score > top { top = score; best = Some(e); }
                else if score == top { best = None; }
            }
            // Preserve two distinct names in a comparison or list.
            if let Some(e) = best.filter(|e| !text.contains(&e.term)) {
                result.push(sound_alike::edit(heard, e, (a, b)));
            }
            if top > 0 { taken.push((a, b)); }
        }
        result
    }
}
