//! Finds words that were heard almost right: "terroberg" for TaroBird, "gutuup" for GitHub.

use std::collections::{HashMap, HashSet};

use crate::common_words::{CommonWords, WordKind};
use crate::diff::TextDiff;
use crate::edit_learning::PARTICLES;
use crate::formatter::ChineseFormatter;
use crate::i18n::ui_text_fmt;
use crate::models::{EditKind, EditRisk, LexiconCategory, LexiconEntry, TextEditItem};
use crate::pinyin::PinyinHelper;

type Span = (usize, usize);

const REWRITES: [(&[u8], &[u8]); 11] = [
    (b"igh", b"i"), (b"ph", b"f"), (b"gh", b"g"), (b"ck", b"k"), (b"qu", b"k"), (b"qw", b"k"),
    (b"sch", b"sk"), (b"ch", b"g"), (b"sh", b"s"), (b"th", b"t"), (b"wh", b"w"),
];

pub(crate) fn letters(text: &str) -> Vec<u8> {
    text.to_lowercase().bytes().filter(|b| b.is_ascii_lowercase() || b.is_ascii_digit()).collect()
}

/// A rough sound of a word. Vowels, voiced and doubled consonants are what recognition confuses.
fn fold(word: &[u8]) -> Vec<u8> {
    let mut text = word.to_vec();
    for (from, to) in REWRITES {
        let mut i = 0;
        while i + from.len() <= text.len() {
            if text[i..].starts_with(from) {
                text.splice(i..i + from.len(), to.iter().copied());
                i += to.len();
            } else {
                i += 1;
            }
        }
    }
    let mut out: Vec<u8> = Vec::new();
    for (i, c) in text.iter().enumerate() {
        let sound: &[u8] = match c {
            b'a' | b'e' | b'i' | b'o' | b'u' | b'y' => b"a",
            b'c' if matches!(text.get(i + 1), Some(b'e' | b'i' | b'y')) => b"s",
            b'x' => b"ks",
            b'c' | b'g' | b'k' | b'q' | b'j' => b"k",
            b'z' | b's' => b"s",
            b'v' | b'f' | b'w' => b"f",
            b'd' | b't' => b"t",
            b'b' | b'p' => b"p",
            b'h' => b"",
            _ => std::slice::from_ref(c),
        };
        for s in sound {
            if out.last() != Some(s) {
                out.push(*s);
            }
        }
    }
    out
}

/// 0 is the same word, 1 is unrelated. Half spelling, half sound.
pub(crate) fn distance(a: &[u8], b: &[u8]) -> f64 {
    folded_distance(a, &fold(a), b, &fold(b))
}

fn folded_distance(a: &[u8], x: &[u8], b: &[u8], y: &[u8]) -> f64 {
    if a.is_empty() || b.is_empty() || x.is_empty() || y.is_empty() {
        return 1.0;
    }
    let part = |p: &[u8], q: &[u8]| TextDiff::levenshtein(p, q) as f64 / p.len().max(q.len()) as f64 / 2.0;
    part(a, b) + part(x, y)
}

/// Short words have near neighbours everywhere, so they must match more closely.
fn limit(length: usize) -> f64 {
    match length {
        6.. => 0.3,
        5 => 0.2,
        _ => 0.13,
    }
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

// MARK: - Automatic correction

struct Term<'a> {
    entry: &'a LexiconEntry,
    key: Vec<u8>,
    sound: Vec<u8>,
}

/// Words close to a lexicon term, unless they are words of their own.
pub(crate) fn edits(text: &str, entries: &[LexiconEntry], words: &CommonWords, blocked: &[Span], context: &crate::SpellingContext) -> Vec<TextEditItem> {
    let mut out = latin_edits(text, entries, words, blocked, context);
    out.extend(chinese_edits(text, entries, words, blocked, context));
    out
}

pub(crate) fn edit(original: &str, entry: &LexiconEntry, range: Span) -> TextEditItem {
    let reason = ui_text_fmt("读音和词库里的「{0}」很像", &[&entry.term]);
    let mut item = TextEditItem::new(
        "", EditKind::AliasCorrection, EditRisk::Medium, original, entry.term.as_str(), reason, true, None, false,
    );
    item.alias_ranges = Some(vec![range]);
    item
}

fn rejects(entry: &LexiconEntry, heard: &str) -> bool {
    entry.rejected_aliases.iter().any(|a| same(a, heard))
}

/// Runs of letters that stand alone: no part of an address, a path, a file name or an identifier.
fn latin_words(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    let joined = |b: u8| b.is_ascii_alphanumeric() || b"_@/-".contains(&b);
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let before = start.checked_sub(1).map(|p| bytes[p]);
        let after = bytes.get(i).copied();
        let dotted = after == Some(b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_alphanumeric);
        if !before.is_some_and(|b| joined(b) || b == b'.') && !after.is_some_and(joined) && !dotted {
            out.push((start, i));
        }
    }
    out
}

pub(crate) fn one_homophone(a: &str, b: &str) -> bool {
    a.chars().count() == 3 && b.chars().count() == 3
        && PinyinHelper::is_pure_cjk(a) && PinyinHelper::is_pure_cjk(b)
        && a.chars().zip(b.chars()).filter(|(x, y)| x != y).count() == 1
        && PinyinHelper::compare_chinese_pinyin(a, b, false) == crate::pinyin::MatchQuality::Exact
}

/// One new homophone of a taught three-character name or its learned pronunciation.
pub(crate) fn name_variant<'a>(heard: &str, entries: &'a [LexiconEntry], words: &CommonWords) -> Option<&'a LexiconEntry> {
    let name = |s: &str| s.chars().count() == 3 && PinyinHelper::is_pure_cjk(s)
        && s.chars().next().is_some_and(|c| crate::formatter::common_surnames().contains(&c));
    if !name(heard) || words.contains(heard) { return None; }
    if crate::formatter::PERSON_TITLES.contains(&heard.chars().skip(1).collect::<String>().as_str())
        || heard.strip_suffix('者').is_some_and(|stem| words.contains(stem)) { return None; }
    let mut candidate = None;
    for entry in entries.iter().filter(|e| e.enabled) {
        if entry.term == heard || entry.aliases.iter().chain(&entry.heard_as).any(|a| a == heard) { return None; }
        if !name(&entry.term) { continue; }
        let mut taught = entry.history_aliases.iter().filter(|a| entry.aliases.contains(a)).peekable();
        let learned = taught.peek().is_some();
        if !one_homophone(heard, &entry.term) && !taught.any(|s| one_homophone(heard, s)) { continue; }
        if candidate.is_some() || !learned || rejects(entry, heard)
            || ChineseFormatter::number_or_negation_risk(heard, &entry.term).is_some() { return None; }
        candidate = Some(entry);
    }
    candidate
}

/// With no surrounding language, only correct a unique name the owner has taught.
/// A learned pronunciation can corroborate a slightly more distant spelling.
pub(crate) fn isolated_name(text: &str, entries: &[LexiconEntry], words: &CommonWords, blocked: &[Span]) -> Option<TextEditItem> {
    let heard = text.trim_matches(|c: char| c.is_whitespace() || ".,!?。，！？".contains(c));
    let start = text.find(heard)?;
    let span = (start, start + heard.len());
    if blocked.iter().any(|b| b.0 < span.1 && span.0 < b.1) { return None; }
    if let Some(name) = name_variant(heard, entries, words) { return Some(edit(heard, name, span)); }
    if !(6..=32).contains(&heard.len()) || !heard.bytes().all(|b| b.is_ascii_alphabetic()) || words.contains(heard) {
        return None;
    }
    let key = letters(heard);
    let mut found = None;
    for entry in entries.iter().filter(|e| e.enabled) {
        if same(&entry.term, heard) || entry.aliases.iter().any(|a| same(a, heard)) { return None; }
        if entry.history_aliases.is_empty() || !(6..=32).contains(&entry.term.len())
            || !entry.term.bytes().all(|b| b.is_ascii_alphabetic()) || rejects(entry, heard) || differs_in_suffix(heard, &entry.term)
        { continue; }
        let name = letters(&entry.term);
        if name.first() != key.first() || name.len().abs_diff(key.len()) > 2
            || name.starts_with(&key) || key.starts_with(&name) { continue; }
        let score = distance(&key, &name);
        if score <= 0.20 || (score <= 0.35 && entry.history_aliases.iter().any(|alias| {
            if alias.len() > 32 || !alias.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ') { return false; }
            let sound = letters(alias);
            sound != name && distance(&key, &sound) <= 0.23
        })) {
            if found.is_some() { return None; }
            found = Some(entry);
        }
    }
    found.map(|e| edit(heard, e, span))
}

fn latin_edits(text: &str, entries: &[LexiconEntry], words: &CommonWords, blocked: &[Span], context: &crate::SpellingContext) -> Vec<TextEditItem> {
    let tokens = latin_words(text);
    if tokens.is_empty() {
        return Vec::new();
    }
    let terms: Vec<Term> = entries
        .iter()
        .filter(|e| e.enabled && e.term.bytes().all(|b| b.is_ascii_alphabetic() || b == b' '))
        .filter_map(|entry| {
            let key = letters(&entry.term);
            (4..=32).contains(&key.len()).then(|| Term { entry, sound: fold(&key), key })
        })
        .collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let spelled: Vec<&str> = tokens.iter().map(|&(s, e)| &text[s..e]).collect();
    // In other languages written with Latin letters every word would look like a mistake.
    let familiar = spelled.iter().filter(|w| words.contains(w)).count();
    if !PinyinHelper::contains_cjk(text) && familiar * 2 < spelled.len() {
        if tokens.len() == 1 { return isolated_name(text, entries, words, blocked).into_iter().collect(); }
        return Vec::new();
    }
    let keys: HashSet<&[u8]> = terms.iter().map(|t| t.key.as_slice()).collect();
    let mut results = Vec::new();
    let mut i = 0;
    'next: while i < tokens.len() {
        for size in (1..=3.min(tokens.len() - i)).rev() {
            let span = (tokens[i].0, tokens[i + size - 1].1);
            let one_space = tokens[i..i + size].windows(2).all(|w| &text[w[0].1..w[1].0] == " ");
            if !one_space || blocked.iter().any(|b| b.0 < span.1 && span.0 < b.1) {
                continue;
            }
            let heard = &text[span.0..span.1];
            let Some(term) = best_match(heard, &spelled[i..i + size], &terms, &keys, words, context) else { continue };
            let repeated = context.rank(&term.entry.term) > 0 && spelled.contains(&term.entry.term.as_str());
            if heard != term.entry.term && !repeated {
                results.push(edit(heard, term.entry, span));
            }
            i += size;
            continue 'next;
        }
        i += 1;
    }
    results
}

fn has_upper(text: &str) -> bool {
    text.chars().any(char::is_uppercase)
}

/// A capital that does not only start a word.
pub(crate) fn is_camel(text: &str) -> bool {
    text.chars().skip(1).any(char::is_uppercase)
}

fn best_match<'t, 'a>(
    heard: &str, parts: &[&str], terms: &'t [Term<'a>], keys: &HashSet<&[u8]>, words: &CommonWords,
    context: &crate::SpellingContext,
) -> Option<&'t Term<'a>> {
    let key = letters(heard);
    // Only the spacing or the capitals differ.
    if let Some(known) = terms.iter().find(|t| t.key == key) {
        if rejects(known.entry, heard) { return None; }
        let term = &known.entry.term;
        if parts.len() == 1 {
            return (heard == term || is_camel(term)).then_some(known);
        }
        // "type less" is English. A name the owner added or taught is not.
        // And an entry typed in lower case must not flatten a well written name.
        let owned = owned(known.entry);
        let english = parts.iter().all(|p| words.kind(p) == Some(WordKind::Word));
        return (has_upper(term) && (owned || !english)).then_some(known);
    }
    if parts.iter().all(|p| words.contains(p)) {
        return None;
    }
    if parts.len() > 1 {
        // "Mac or", "cloud AI": a term or an abbreviation next to an unrelated word.
        if parts.iter().any(|p| p.len() == 1 || (**p == p.to_uppercase() && words.contains(p))) {
            return None;
        }
        for a in 0..parts.len() {
            for b in a + 1..=parts.len() {
                if b - a < parts.len() && keys.contains(letters(&parts[a..b].concat()).as_slice()) {
                    return None;
                }
            }
        }
    }
    let sound = fold(&key);
    let mut best: Option<(f64, &Term)> = None;
    let mut tied = false;
    for term in terms {
        let gap = term.key.len().abs_diff(key.len());
        if term.sound.first() != sound.first()
            || gap > if parts.len() > 1 { 2 } else { 4 }
            || rejects(term.entry, heard)
            || differs_in_suffix(heard, &term.entry.term)
            // InputMethod is a word of its own next to InputMethodKit.
            || (gap > 1 && (term.key.starts_with(&key) || key.starts_with(&term.key)))
        {
            continue;
        }
        let score = folded_distance(&key, &sound, &term.key, &term.sound);
        if score > limit(term.key.len()) { continue; }
        if let Some((prev, other)) = best {
            if score > prev { continue; }
            if score == prev {
                let rank = context.rank(&term.entry.term);
                let previous = context.rank(&other.entry.term);
                if rank > 0 && rank == previous && term.entry.term != other.entry.term { tied = true; }
                if rank <= previous { continue; }
            }
        }
        best = Some((score, term));
        tied = false;
    }
    if tied { None } else { best.map(|b| b.1) }
}

/// SwiftPM is not a misheard SwiftUI.
fn differs_in_suffix(a: &str, b: &str) -> bool {
    fn split(s: &str) -> (&str, &str) {
        s.split_at(s.trim_end_matches(char::is_uppercase).len())
    }
    let (x, y) = (split(a), split(b));
    !x.0.is_empty() && same(x.0, y.0) && x.1.len() > 1 && y.1.len() > 1 && x.1 != y.1
}

/// How a character is read. Empty for anything that is not Chinese.
struct Reading {
    full: String,
    fuzzy: String,
    rhyme: String,
}

fn readings(chars: impl IntoIterator<Item = char>) -> Vec<Reading> {
    let read = |c: char| {
        let full = if PinyinHelper::is_cjk_char(c) { PinyinHelper::compact(c.encode_utf8(&mut [0; 4])) } else { String::new() };
        let fuzzy = if full.is_empty() { String::new() } else { PinyinHelper::fuzzy_normalize(&full) };
        Reading { fuzzy, rhyme: full.trim_start_matches(|c| !"aeiouv".contains(c)).to_owned(), full }
    };
    chars.into_iter().map(read).collect()
}

/// Chinese text with the sound of every character.
struct Spoken<'a> {
    text: &'a str,
    sounds: Vec<Reading>,
    offsets: Vec<usize>,
    /// Characters that belong to no longer word and are not grammar either.
    loose: Vec<bool>,
    starts: HashSet<usize>,
}

impl<'a> Spoken<'a> {
    fn new(text: &'a str, words: &CommonWords) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let segments = words.segments(&chars);
        let mut loose = vec![false; chars.len()];
        for s in segments.iter().filter(|s| s.len() == 1) {
            loose[s.start] = !PARTICLES.contains(chars[s.start]);
        }
        Self {
            text,
            offsets: text.char_indices().map(|(i, _)| i).chain([text.len()]).collect(),
            loose,
            starts: segments.iter().map(|s| s.start).chain([chars.len()]).collect(),
            sounds: readings(chars),
        }
    }

    fn range(&self, start: usize, len: usize) -> Span {
        (self.offsets[start], self.offsets[start + len])
    }

    fn heard(&self, start: usize, len: usize) -> &'a str {
        &self.text[self.offsets[start]..self.offsets[start + len]]
    }

    /// Every character is left over, so together they are a word nobody knows.
    fn leftover(&self, start: usize, len: usize) -> bool {
        self.loose[start..start + len].iter().all(|&l| l)
    }

    /// Starts and ends where other words do.
    fn whole(&self, start: usize, len: usize) -> bool {
        self.starts.contains(&start) && self.starts.contains(&(start + len))
    }
}

/// Names of two to eight characters, longest first.
fn chinese_terms<'a>(entries: impl Iterator<Item = &'a LexiconEntry>) -> Vec<(&'a LexiconEntry, usize)> {
    let mut terms: Vec<_> = entries
        .filter(|e| e.enabled && PinyinHelper::is_pure_cjk(&e.term))
        .map(|e| (e, e.term.chars().count()))
        .filter(|(_, size)| (2..=8).contains(size))
        .collect();
    terms.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    terms
}

/// Chinese names that sound the same. Two characters are easily another word,
/// so they must also be left over when the sentence is split into words.
fn chinese_edits(text: &str, entries: &[LexiconEntry], words: &CommonWords, blocked: &[Span], context: &crate::SpellingContext) -> Vec<TextEditItem> {
    let terms = chinese_terms(entries.iter());
    if terms.is_empty() || !PinyinHelper::contains_cjk(text) {
        return Vec::new();
    }
    let spoken = Spoken::new(text, words);
    let known: HashSet<&str> = entries.iter().map(|e| e.term.as_str()).collect();
    let mut taken = blocked.to_vec();
    // Same span only, keeping the longest-match order. An exact reading
    // outranks a fuzzy reading even when the latter was visible in the window.
    let mut results: Vec<TextEditItem> = Vec::new();
    let mut choices: HashMap<Span, (usize, u8)> = HashMap::new();
    let mut skipped = HashSet::new();
    for (entry, size) in terms {
        let want = readings(entry.term.chars());
        for (start, sounds) in spoken.sounds.windows(size).enumerate() {
            let fuzzy = sounds.iter().zip(&want).filter(|(a, b)| a.full != b.full).count();
            if sounds[0].full.is_empty()
                || fuzzy > usize::from(size >= 3)
                || !sounds.iter().zip(&want).all(|(a, b)| a.fuzzy == b.fuzzy)
                || !(size > 3 || size == 3 && fuzzy == 0 || spoken.leftover(start, size))
            {
                continue;
            }
            let (heard, range) = (spoken.heard(start, size), spoken.range(start, size));
            if heard == entry.term || words.contains(heard) || known.contains(heard) || rejects(entry, heard)
                || ChineseFormatter::number_or_negation_risk(heard, &entry.term).is_some()
            {
                continue;
            }
            if size == 3 && !context.is_empty() {
                let rank = context.rank(&entry.term);
                let score = if fuzzy == 0 { 4 + rank } else { rank };
                if let Some(&(i, old)) = choices.get(&range) {
                    if score == old && rank > 0 && results[i].replacement != entry.term { skipped.insert(i); }
                    if score <= old { continue; }
                    skipped.insert(i);
                } else {
                    if taken.iter().any(|t| t.0 < range.1 && range.0 < t.1) { continue; }
                    taken.push(range);
                }
                choices.insert(range, (results.len(), score));
                if rank > 0 && text.contains(&entry.term) { skipped.insert(results.len()); }
            } else {
                if taken.iter().any(|t| t.0 < range.1 && range.0 < t.1) { continue; }
                taken.push(range);
            }
            results.push(edit(heard, entry, range));
        }
    }
    if skipped.is_empty() { return results; }
    results.into_iter().enumerate().filter_map(|(i, edit)| (!skipped.contains(&i)).then_some(edit)).collect()
}

// MARK: - Left for the polish model to decide

/// A word in the text that the owner may have meant differently. 实验 is a word, but so is their colleague 时砚,
/// and only the rest of the sentence tells which one was said.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SoundHint {
    pub heard: String,
    pub meant: String,
}

const MOST_HINTS: usize = 8;

pub(crate) fn hints(text: &str, entries: &[LexiconEntry], words: &CommonWords, blocked: &[Span]) -> Vec<SoundHint> {
    // Ordinary words that ship with the app need no help, unless the owner added them.
    let terms = || entries.iter().filter(|e| e.enabled && (owned(e) || words.kind(&e.term) != Some(WordKind::Word)));
    let known: HashSet<&str> = entries.iter().map(|e| e.term.as_str()).collect();
    let mut found: Vec<(f64, usize, SoundHint)> = Vec::new();
    let mut add = |entry: &LexiconEntry, score: f64, range: Span| {
        let heard = &text[range.0..range.1];
        if heard != entry.term && !known.contains(heard) && !rejects(entry, heard)
            && !blocked.iter().any(|b| b.0 < range.1 && range.0 < b.1)
        {
            found.push((score, range.0, SoundHint { heard: heard.into(), meant: entry.term.clone() }));
        }
    };

    // The owner has made this very change before.
    for entry in entries.iter().filter(|e| e.enabled) {
        for heard in &entry.heard_as {
            if let Some(&range) = crate::formatter::find_alias_matches(text, heard, &[]).first() {
                add(entry, -1.0, range);
            }
        }
    }

    let chinese = chinese_terms(terms());
    if !chinese.is_empty() && PinyinHelper::contains_cjk(text) {
        let spoken = Spoken::new(text, words);
        for (entry, size) in chinese {
            let want = readings(entry.term.chars());
            let most = if size == 2 || !owned(entry) { 0.15 } else { 0.34 };
            for (start, sounds) in spoken.sounds.windows(size).enumerate() {
                let total: f64 = sounds.iter().zip(&want).map(|(a, b)| syllable_distance(a, b)).sum();
                if total > most * size as f64 || !spoken.whole(start, size) {
                    continue;
                }
                let heard = spoken.heard(start, size);
                // 十一 and 不是 carry the facts of the sentence.
                if size == 2 && ChineseFormatter::number_or_negation_risk(heard, &entry.term).is_some() {
                    continue;
                }
                // 是一周 is a verb and a time, not one word.
                let grammar = |c: Option<char>| c.is_some_and(|c| PARTICLES.contains(c));
                if !words.contains(heard) && (grammar(heard.chars().next()) || grammar(heard.chars().next_back())) {
                    continue;
                }
                add(entry, total / size as f64, spoken.range(start, size));
            }
        }
    }

    let latin: Vec<Term> = terms()
        .filter(|e| e.term.bytes().all(|b| b.is_ascii_alphabetic() || b == b' '))
        // Half the short words in English sound like some abbreviation.
        .filter(|e| owned(e) || e.term != e.term.to_uppercase())
        .map(|entry| {
            let key = letters(&entry.term);
            Term { entry, sound: fold(&key), key }
        })
        .filter(|t| (4..=32).contains(&t.key.len()))
        .collect();
    let tokens = if latin.is_empty() { Vec::new() } else { latin_words(text) };
    for i in 0..tokens.len() {
        for size in 1..=3.min(tokens.len() - i) {
            let parts = &tokens[i..i + size];
            let span = (parts[0].0, parts[size - 1].1);
            let key = letters(&text[span.0..span.1]);
            if key.len() < 3 || !parts.windows(2).all(|w| &text[w[0].1..w[1].0] == " ") {
                continue;
            }
            let ordinary = parts.iter().all(|&(s, e)| words.contains(&text[s..e]));
            let sound = fold(&key);
            for term in latin.iter().filter(|t| t.key != key && t.key.len().abs_diff(key.len()) <= 4) {
                let score = folded_distance(&key, &sound, &term.key, &term.sound);
                let most = if term.key.len() == 4 { 0.2 } else { 0.3 };
                if score <= if ordinary { most } else { most + 0.1 } {
                    add(term.entry, score, span);
                }
            }
        }
    }

    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut best: Vec<(usize, SoundHint)> = Vec::new();
    for (_, at, hint) in found {
        let same_word = best.iter().filter(|(_, h)| h.heard == hint.heard).count();
        if best.len() < MOST_HINTS && same_word < 2 && !best.iter().any(|(_, h)| *h == hint) {
            best.push((at, hint));
        }
    }
    best.sort_by_key(|(at, _)| *at);
    best.into_iter().map(|(_, hint)| hint).collect()
}

/// Typed in or taught by the owner, not shipped with the app.
pub(crate) fn owned(entry: &LexiconEntry) -> bool {
    entry.category == LexiconCategory::Custom || !entry.history_aliases.is_empty() || !entry.heard_as.is_empty()
}

// MARK: - Would a listener confuse these two?

/// Looser than the automatic correction, because here the owner has already replaced one with the other.
/// `nonsense`: what was heard is not a word at all, so the owner had no other reason to replace it.
pub(crate) fn plausible(heard: &str, meant: &str, nonsense: bool) -> bool {
    if PinyinHelper::is_pure_cjk(heard) && PinyinHelper::is_pure_cjk(meant) {
        let (x, y) = (readings(heard.chars()), readings(meant.chars()));
        let total: f64 = x.iter().zip(&y).map(|(a, b)| syllable_distance(a, b)).sum();
        return x.len() == y.len() && total / x.len() as f64 <= 0.34;
    }
    if !PinyinHelper::contains_cjk(heard) && !PinyinHelper::contains_cjk(meant) {
        let (x, y) = (letters(heard), letters(meant));
        // Measured on 120 spoken product names: 95 of 98 nonsense words get learned instead of 82,
        // while an unrelated name passes in less than 2% of all pairs.
        let limit = match nonsense && x.len() >= 4 {
            false => 0.45,
            true if x.first() == y.first() => 0.6,
            true => 0.5,
        };
        return distance(&x, &y) <= limit;
    }
    // "yunsim" and 云栖木 can only be compared by sound. Recognition mixes up l and r here too.
    let spoken = |s: &str| -> Vec<u8> {
        letters(&PinyinHelper::compact(s)).into_iter().map(|b| if b == b'r' { b'l' } else { b }).collect()
    };
    distance(&spoken(heard), &spoken(meant)) <= 0.5
}

fn syllable_distance(a: &Reading, b: &Reading) -> f64 {
    if a.full.is_empty() || b.full.is_empty() {
        9.0
    } else if a.full == b.full {
        0.0
    } else if a.fuzzy == b.fuzzy {
        0.15
    } else if a.rhyme == b.rhyme || a.full.starts_with(&b.full) || b.full.starts_with(&a.full) {
        0.5
    } else {
        1.0
    }
}
