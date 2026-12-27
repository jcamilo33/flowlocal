//! Deterministic clean-up of the raw transcription plus dictionary and snippets.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Pt,
    En,
    /// Unknown or any other language: only hesitations that are words in no
    /// supported language are removed.
    Other,
}

impl Lang {
    pub fn from_code(code: &str) -> Lang {
        match code.to_ascii_lowercase().as_str() {
            "pt" | "portuguese" => Lang::Pt,
            "en" | "english" => Lang::En,
            _ => Lang::Other,
        }
    }
}

/// A dictionary word (`replacement` empty), a replacement, or a snippet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub phrase: String,
    pub replacement: Option<String>,
    pub is_snippet: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formatted {
    pub text: String,
    /// Ids of the entries found in the text, each once.
    pub applied: Vec<String>,
}

const FILLERS_COMMON: &[&str] = &[
    "hã", "hãn", "hãã", "hããã", "ahn", "ãhn", "hmm", "hm", "hum", "mmm",
    "uhm", "umm", "uhh", "uhhh", "ehm", "ahm", "éé", "ééé", "ãã", "ããã", "uh", "erm",
];
const FILLERS_PT: &[&str] = &[];
// "um" is an article in Portuguese, so it is a hesitation only in English.
const FILLERS_EN: &[&str] = &["um", "er", "ah", "eh"];

/// Sounds whisper writes in parentheses when nobody is speaking.
const NON_SPEECH: &[&str] = &[
    "música", "musica", "music", "risos", "riso", "risadas", "risada", "suspira", "suspiros", "laughs", "laughter", "aplausos", "applause",
    "silêncio", "silencio", "silence", "blank_audio", "blank audio", "inaudível", "inaudivel",
    "inaudible", "tosse", "coughs", "cough", "suspiro", "sighs", "sigh", "ruído", "ruido",
    "noise", "som", "sound", "vento", "wind", "respiração", "breathing", "clique", "click",
    "música de fundo", "background music", "no speech", "sem fala", "speaking in foreign language",
    "speaking foreign language",
];

/// Whole outputs whisper invents for silence, learned from subtitle credits.
const HALLUCINATIONS: &[&str] = &[
    "legendas pela comunidade amara.org",
    "legendas pela comunidade amara.org.",
    "subtitles by the amara.org community",
    "subtitles by the amara.org community.",
];

/// What whisper writes for a tap with no word in it. Said for real, these take
/// longer than `TAP_MS`; every one under it in the history was invented.
const TAP_HALLUCINATIONS: &[&str] = &[
    "e aí", "obrigado", "obrigada", "obrigado por assistir", "obrigada por assistir",
    "tchau", "thank you", "thanks", "thank you for watching", "thanks for watching", "you", "bye",
];
const TAP_MS: i64 = 1_200;

/// True when a dictation this short came back as one of whisper's stock phrases.
pub fn is_tap_hallucination(text: &str, duration_ms: i64) -> bool {
    if duration_ms >= TAP_MS {
        return false;
    }
    let phrase = text.trim().trim_end_matches(|c: char| c.is_ascii_punctuation()).to_lowercase();
    TAP_HALLUCINATIONS.contains(&phrase.as_str())
}

pub fn format(raw: &str, lang: Lang, entries: &[Entry]) -> Formatted {
    format_with_options(raw, lang, entries, true)
}

pub fn format_with_options(raw: &str, lang: Lang, entries: &[Entry], fuzzy_dictionary: bool) -> Formatted {
    let stripped = strip_non_speech(raw);
    let mut words: Vec<&str> = stripped.split_whitespace().filter(|w| !is_filler(w, lang)).collect();
    // A hesitation removed from the middle can leave a lone punctuation token behind.
    words.retain(|w| w.chars().any(|c| c.is_alphanumeric()) || w.chars().count() > 1);
    let collapsed = collapse_stutters(&words);
    let mut text = collapsed.join(" ");
    // Only punctuation or symbols left ("...", "♪♪"): nothing was said.
    if !text.chars().any(char::is_alphanumeric) {
        text.clear();
    }
    if HALLUCINATIONS.contains(&text.to_lowercase().as_str()) {
        text.clear();
    }
    let text = capitalize_first(&text);
    apply_entries(&text, entries, fuzzy_dictionary)
}

/// Words the engine should prefer when spelling: entries without a replacement.
pub fn initial_prompt(entries: &[Entry]) -> String {
    const MAX_CHARS: usize = 800;
    let mut out = String::new();
    for e in entries.iter().filter(|e| e.replacement.as_deref().map_or(true, str::is_empty)) {
        let phrase = e.phrase.trim();
        if phrase.is_empty() {
            continue;
        }
        if out.chars().count() + phrase.chars().count() + 2 > MAX_CHARS {
            break;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(phrase);
    }
    out
}

pub fn count_words(text: &str) -> u32 {
    text.split_whitespace().filter(|w| w.chars().any(|c| c.is_alphanumeric())).count() as u32
}

/// Collapses 3+ consecutive repetitions of the same alphabetic word ("eu eu eu eu" -> "eu").
fn collapse_stutters<'a>(words: &[&'a str]) -> Vec<&'a str> {
    let mut out = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        let lower = word.to_lowercase();
        if !lower.is_empty() && lower.chars().all(|c| c.is_alphabetic()) {
            let mut count = 1;
            while i + count < words.len() && words[i + count].to_lowercase() == lower {
                count += 1;
            }
            out.push(word);
            i += if count >= 3 { count } else { 1 };
        } else {
            out.push(word);
            i += 1;
        }
    }
    out
}

fn is_non_speech_parenthetical(inner: &str) -> bool {
    let norm = inner.trim().to_lowercase();
    NON_SPEECH.iter().any(|marker| {
        norm == *marker
            || norm.starts_with(&format!("{marker} "))
            || norm.starts_with(&format!("{marker},"))
            || norm.starts_with(&format!("{marker}:"))
    })
}

fn strip_non_speech(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find(['[', '(', '*']) {
        let open = rest[start..].chars().next().unwrap();
        let close = match open {
            '[' => ']',
            '(' => ')',
            _ => '*',
        };
        let after = &rest[start + open.len_utf8()..];
        match after.find(close) {
            Some(end) => {
                let inner = &after[..end];
                let drop = match open {
                    // Nobody dictates brackets or asterisks: whisper writes them around sounds.
                    '[' | '*' => true,
                    _ => is_non_speech_parenthetical(inner),
                };
                out.push_str(&rest[..start]);
                if !drop {
                    out.push(open);
                    out.push_str(inner);
                    out.push(close);
                } else {
                    out.push(' ');
                }
                rest = &after[end + close.len_utf8()..];
            }
            None => {
                out.push_str(&rest[..start + open.len_utf8()]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn is_filler(token: &str, lang: Lang) -> bool {
    let core: String = token
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    if core.is_empty() {
        return false;
    }
    let by_lang: &[&str] = match lang {
        Lang::Pt => FILLERS_PT,
        Lang::En => FILLERS_EN,
        Lang::Other => &[],
    };
    FILLERS_COMMON.contains(&core.as_str()) || by_lang.contains(&core.as_str())
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

struct Segment {
    text: String,
    /// Already produced by an entry: later (shorter) entries must not touch it.
    locked: bool,
}

fn apply_entries(text: &str, entries: &[Entry], fuzzy_dictionary: bool) -> Formatted {
    let mut ordered: Vec<&Entry> = entries.iter().filter(|e| !e.phrase.trim().is_empty()).collect();
    // Longest phrase first, so "Maria Clara Silva" wins over "Maria".
    ordered.sort_by(|a, b| {
        b.phrase.chars().count().cmp(&a.phrase.chars().count()).then_with(|| a.phrase.cmp(&b.phrase))
    });

    let mut segments = vec![Segment { text: text.to_string(), locked: false }];
    let mut applied = Vec::new();

    for entry in &ordered {
        let phrase = entry.phrase.trim();
        let replacement = entry.replacement.as_deref().filter(|r| !r.is_empty());
        let mut next = Vec::with_capacity(segments.len());
        let mut hit = false;
        let mut offset = 0usize;
        for seg in segments {
            if seg.locked {
                offset += seg.text.len();
                next.push(seg);
                continue;
            }
            let mut cursor = 0usize;
            for (start, end) in find_whole_word(&seg.text, phrase) {
                hit = true;
                if start > cursor {
                    next.push(Segment { text: seg.text[cursor..start].to_string(), locked: false });
                }
                let out = match replacement {
                    Some(r) if !entry.is_snippet && offset + start == 0 => capitalize_first(r),
                    Some(r) => r.to_string(),
                    None => phrase.to_string(),
                };
                next.push(Segment { text: out, locked: true });
                cursor = end;
            }
            if cursor < seg.text.len() {
                next.push(Segment { text: seg.text[cursor..].to_string(), locked: false });
            }
            offset += seg.text.len();
        }
        segments = next;
        if hit {
            applied.push(entry.id.clone());
        }
    }

    if fuzzy_dictionary {
        apply_fuzzy_segments(&mut segments, &ordered, &mut applied);
    }

    Formatted { text: segments.into_iter().map(|s| s.text).collect(), applied }
}

// ---- Fuzzy + phonetic matching for dictionary words --------------------

struct FuzzyKey<'a> {
    entry: &'a Entry,
    key: String,
    output: String,
}

fn fold_latin_char(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
        'ç' | 'Ç' => 'c',
        'ñ' | 'Ñ' => 'n',
        other => other.to_ascii_lowercase(),
    }
}

fn normalize_key(s: &str) -> String {
    s.chars()
        .map(fold_latin_char)
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn extract_punctuation(word: &str) -> (&str, &str) {
    let prefix_end = word.char_indices().find(|(_, c)| c.is_alphanumeric()).map(|(i, _)| i).unwrap_or(word.len());
    let suffix_start = word
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_alphanumeric())
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    let prefix = if prefix_end > 0 { &word[..prefix_end] } else { "" };
    let suffix = if suffix_start < word.len() { &word[suffix_start..] } else { "" };
    (prefix, suffix)
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b_bytes = b.as_bytes();
    let mut prev: Vec<usize> = (0..=b_bytes.len()).collect();
    let mut curr = vec![0usize; b_bytes.len() + 1];
    for (i, ca) in a.bytes().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_bytes.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (curr[j] + 1).min(prev[j + 1] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_bytes.len()]
}

fn soundex(word: &str) -> [u8; 4] {
    let bytes: Vec<u8> = word.bytes().filter(|b| b.is_ascii_alphabetic()).map(|b| b.to_ascii_uppercase()).collect();
    let mut code = [b'0'; 4];
    if bytes.is_empty() {
        return code;
    }
    let digit = |b: u8| -> u8 {
        match b {
            b'B' | b'F' | b'P' | b'V' => b'1',
            b'C' | b'G' | b'J' | b'K' | b'Q' | b'S' | b'X' | b'Z' => b'2',
            b'D' | b'T' => b'3',
            b'L' => b'4',
            b'M' | b'N' => b'5',
            b'R' => b'6',
            _ => b'0',
        }
    };
    code[0] = bytes[0];
    let mut idx = 1;
    let mut last = digit(bytes[0]);
    for &b in &bytes[1..] {
        let d = digit(b);
        if d != b'0' && d != last {
            code[idx] = d;
            idx += 1;
            if idx == 4 {
                break;
            }
        }
        last = d;
    }
    code
}

/// Lightweight PT/EN phonetic skeleton (e.g. "kuber" / "kube", "chargeb" / "chargebee").
fn phonetic_skeleton(word: &str) -> String {
    let replaced = word
        .replace("ph", "f")
        .replace("qu", "k")
        .replace("ch", "x")
        .replace("sh", "x")
        .replace("ck", "k")
        .replace("ee", "i")
        .replace("ea", "i");
    let mut out = String::with_capacity(replaced.len());
    let mut prev = '\0';
    for ch in replaced.chars() {
        let mapped = match ch {
            'y' => 'i',
            'c' | 'q' => 'k',
            'w' => 'v',
            'z' => 's',
            other => other,
        };
        if mapped != prev {
            out.push(mapped);
            prev = mapped;
        }
    }
    out
}

fn phonetic_match(a: &str, b: &str) -> bool {
    let alpha_only = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic());
    if !alpha_only(a) || !alpha_only(b) {
        return false;
    }
    soundex(a) == soundex(b) || phonetic_skeleton(a) == phonetic_skeleton(b)
}

fn best_fuzzy_match<'a>(candidate: &str, keys: &'a [FuzzyKey<'a>]) -> Option<(&'a FuzzyKey<'a>, f64)> {
    const THRESHOLD: f64 = 0.28;
    let cand_len = candidate.len();
    if cand_len < 4 || cand_len > 50 || !candidate.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let mut best: Option<(&FuzzyKey, f64)> = None;
    for fk in keys {
        let key_len = fk.key.len();
        let max_len = cand_len.max(key_len);
        let len_diff = cand_len.abs_diff(key_len) as f64;
        let max_allowed = (max_len as f64 * 0.28).max(2.0);
        if len_diff > max_allowed {
            continue;
        }
        let raw_score = levenshtein(candidate, &fk.key) as f64 / max_len as f64;
        let score = if phonetic_match(candidate, &fk.key) { raw_score * 0.35 } else { raw_score };
        if score <= THRESHOLD && best.as_ref().is_none_or(|(_, b)| score < *b) {
            best = Some((fk, score));
        }
    }
    best
}

fn apply_fuzzy_segments(segments: &mut Vec<Segment>, ordered: &[&Entry], applied: &mut Vec<String>) {
    let keys: Vec<FuzzyKey> = ordered
        .iter()
        .filter(|e| !e.is_snippet)
        .filter_map(|e| {
            let phrase = e.phrase.trim();
            let key = normalize_key(phrase);
            if key.len() < 4 {
                return None;
            }
            let output = e
                .replacement
                .as_deref()
                .filter(|r| !r.is_empty())
                .unwrap_or(phrase)
                .to_string();
            Some(FuzzyKey { entry: e, key, output })
        })
        .collect();
    if keys.is_empty() {
        return;
    }

    let mut next_segments = Vec::with_capacity(segments.len());
    let mut offset = 0usize;
    for seg in segments.drain(..) {
        if seg.locked || seg.text.trim().is_empty() {
            offset += seg.text.len();
            next_segments.push(seg);
            continue;
        }
        // Tokenize preserving exact byte spans of whitespace and non-whitespace runs.
        let mut tokens: Vec<(usize, usize, &str)> = Vec::new();
        let mut in_tok = false;
        let mut tok_start = 0;
        for (idx, ch) in seg.text.char_indices() {
            if ch.is_whitespace() {
                if in_tok {
                    tokens.push((tok_start, idx, &seg.text[tok_start..idx]));
                    in_tok = false;
                }
            } else if !in_tok {
                tok_start = idx;
                in_tok = true;
            }
        }
        if in_tok {
            tokens.push((tok_start, seg.text.len(), &seg.text[tok_start..]));
        }
        if tokens.is_empty() {
            offset += seg.text.len();
            next_segments.push(seg);
            continue;
        }

        let mut cursor = 0usize;
        let mut i = 0usize;
        while i < tokens.len() {
            let mut chosen: Option<(usize, &FuzzyKey, f64)> = None;
            for n in (1..=3).rev() {
                if i + n > tokens.len() {
                    continue;
                }
                // Do not cross sentence/clause punctuation inside a multi-word n-gram.
                if tokens[i..i + n - 1]
                    .iter()
                    .any(|(_, _, w)| !extract_punctuation(w).1.is_empty())
                {
                    continue;
                }
                let candidate: String = tokens[i..i + n]
                    .iter()
                    .map(|(_, _, w)| normalize_key(w))
                    .collect();
                if let Some((fk, score)) = best_fuzzy_match(&candidate, &keys) {
                    if n > 1 {
                        let dist_full = levenshtein(&candidate, &fk.key);
                        let drop_first: String = tokens[i + 1..i + n].iter().map(|(_, _, w)| normalize_key(w)).collect();
                        let drop_last: String = tokens[i..i + n - 1].iter().map(|(_, _, w)| normalize_key(w)).collect();
                        if levenshtein(&drop_first, &fk.key) <= dist_full || levenshtein(&drop_last, &fk.key) <= dist_full {
                            continue;
                        }
                    }
                    if chosen.as_ref().is_none_or(|(_, _, s)| score < *s) {
                        chosen = Some((n, fk, score));
                    }
                }
            }

            if let Some((n, fk, _)) = chosen {
                let start = tokens[i].0;
                let end = tokens[i + n - 1].1;
                let (prefix, _) = extract_punctuation(tokens[i].2);
                let (_, suffix) = extract_punctuation(tokens[i + n - 1].2);
                let match_start = start + prefix.len();
                let match_end = end - suffix.len();
                if match_start > cursor {
                    next_segments.push(Segment { text: seg.text[cursor..match_start].to_string(), locked: false });
                }
                let out = if offset + match_start == 0 && fk.entry.replacement.is_some() {
                    capitalize_first(&fk.output)
                } else {
                    fk.output.clone()
                };
                next_segments.push(Segment { text: out, locked: true });
                if !applied.contains(&fk.entry.id) {
                    applied.push(fk.entry.id.clone());
                }
                cursor = match_end;
                i += n;
            } else {
                i += 1;
            }
        }
        if cursor < seg.text.len() {
            next_segments.push(Segment { text: seg.text[cursor..].to_string(), locked: false });
        }
        offset += seg.text.len();
    }
    *segments = next_segments;
}

/// Byte ranges where `phrase` occurs in `text` as a whole word, ignoring case.
fn find_whole_word(text: &str, phrase: &str) -> Vec<(usize, usize)> {
    let needle: Vec<char> = phrase.chars().flat_map(char::to_lowercase).collect();
    let mut found = Vec::new();
    if needle.is_empty() {
        return found;
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        if let Some(end_idx) = match_at(&chars, i, &needle) {
            let before_ok = i == 0 || !chars[i - 1].1.is_alphanumeric();
            let after_ok = end_idx == chars.len() || !chars[end_idx].1.is_alphanumeric();
            if before_ok && after_ok {
                let start = chars[i].0;
                let end = if end_idx == chars.len() { text.len() } else { chars[end_idx].0 };
                found.push((start, end));
                i = end_idx;
                continue;
            }
        }
        i += 1;
    }
    found
}

/// Index one past the last text char when `needle` matches at `from`.
fn match_at(chars: &[(usize, char)], from: usize, needle: &[char]) -> Option<usize> {
    let mut n = 0;
    let mut i = from;
    while n < needle.len() {
        let (_, c) = *chars.get(i)?;
        for lower in c.to_lowercase() {
            if needle.get(n) != Some(&lower) {
                return None;
            }
            n += 1;
        }
        i += 1;
    }
    Some(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(phrase: &str) -> Entry {
        Entry { id: phrase.into(), phrase: phrase.into(), replacement: None, is_snippet: false }
    }
    fn repl(phrase: &str, to: &str) -> Entry {
        Entry { id: phrase.into(), phrase: phrase.into(), replacement: Some(to.into()), is_snippet: false }
    }
    fn snippet(phrase: &str, to: &str) -> Entry {
        Entry { id: phrase.into(), phrase: phrase.into(), replacement: Some(to.into()), is_snippet: true }
    }
    fn text(raw: &str, lang: Lang, entries: &[Entry]) -> String {
        format(raw, lang, entries).text
    }

    #[test]
    fn cleanup() {
        assert_eq!(text("  olá   mundo ", Lang::Pt, &[]), "Olá mundo");
        assert_eq!(text("[BLANK_AUDIO] teste", Lang::Pt, &[]), "Teste");
        assert_eq!(text("teste (música) final", Lang::Pt, &[]), "Teste final");
        assert_eq!(text("(risadas) (Música tocando) ... *suspira*", Lang::Pt, &[]), "");
        assert_eq!(text("água\n\n fria", Lang::Pt, &[]), "Água fria");
        // parentheses with real content are speech, not a marker
        assert_eq!(text("o horário (de Brasília) vale", Lang::Pt, &[]), "O horário (de Brasília) vale");
        assert_eq!(text("", Lang::Pt, &[]), "");
    }

    #[test]
    fn collapses_stutters() {
        assert_eq!(text("eu eu eu eu acho que sim", Lang::Pt, &[]), "Eu acho que sim");
        assert_eq!(text("o sistema sistema sistema travou", Lang::Pt, &[]), "O sistema travou");
        // 2 repetitions are kept (could be emphasis or valid grammar)
        assert_eq!(text("muito muito bom", Lang::Pt, &[]), "Muito muito bom");
    }

    #[test]
    fn fuzzy_dictionary_corrects_phonetic_and_spaced_variants() {
        let d = [word("RustDesk"), word("Postgres"), word("FlowLocal"), word("ChargeBee"), repl("Hercnys", "Hetzner")];
        assert_eq!(
            text("o rust desk e o post gres rodam no flow local com charge b.", Lang::Pt, &d),
            "O RustDesk e o Postgres rodam no FlowLocal com ChargeBee."
        );
        assert_eq!(text("subir no hercnes hoje", Lang::Pt, &d), "Subir no Hetzner hoje");
        // disabled falls back to exact only
        assert_eq!(
            format_with_options("o rust desk rodam", Lang::Pt, &d, false).text,
            "O rust desk rodam"
        );
    }

    #[test]
    fn non_speech_is_empty() {
        for raw in ["[BLANK_AUDIO]", "(música)", " ", "[Música] (risos)", "Legendas pela comunidade Amara.org"] {
            assert_eq!(text(raw, Lang::Pt, &[]), "", "{raw:?}");
        }
        assert_eq!(text("Obrigado.", Lang::Pt, &[]), "Obrigado.");
    }

    #[test]
    fn stock_phrase_on_a_tap_is_invented() {
        for (said, ms) in [("E aí", 520), ("Obrigado.", 1_000), ("E aí", 1_120), ("Thank you.", 800)] {
            assert!(is_tap_hallucination(said, ms), "{said:?} in {ms} ms");
        }
        assert!(!is_tap_hallucination("Obrigado.", 1_400));
        assert!(!is_tap_hallucination("OK.", 960));
        assert!(!is_tap_hallucination("Obrigado pela ajuda.", 1_000));
    }

    #[test]
    fn fillers_by_language() {
        assert_eq!(text("hã, eu acho que, ahn, sim", Lang::Pt, &[]), "Eu acho que, sim");
        assert_eq!(text("um carro", Lang::Pt, &[]), "Um carro");
        assert_eq!(text("um, I think", Lang::En, &[]), "I think");
        assert_eq!(text("o humor do hummus", Lang::Pt, &[]), "O humor do hummus");
        assert_eq!(text("eu comprei um carro e um barco", Lang::Pt, &[]), "Eu comprei um carro e um barco");
        assert_eq!(text("um, hmm, dois", Lang::Other, &[]), "Um, dois");
    }

    #[test]
    fn replacement_whole_word() {
        let d = [repl("btw", "by the way")];
        assert_eq!(text("btw eu vou", Lang::Pt, &d), "By the way eu vou");
        assert_eq!(text("subtweet", Lang::Pt, &d), "Subtweet");
        assert_eq!(text("abtw eu", Lang::Pt, &d), "Abtw eu");
        assert_eq!(text("btws eu", Lang::Pt, &d), "Btws eu");
        assert_eq!(text("eu vou, BTW, amanhã", Lang::Pt, &d), "Eu vou, by the way, amanhã");
        assert_eq!(format("subtweet", Lang::Pt, &d).applied, Vec::<String>::new());
    }

    #[test]
    fn canonical_spelling_longest_first() {
        let d = [word("Maria"), word("Wispr Flow"), word("Maria Clara Silva")];
        assert_eq!(text("usei o wispr flow hoje", Lang::Pt, &d), "Usei o Wispr Flow hoje");
        assert_eq!(text("maria clara silva", Lang::Pt, &d), "Maria Clara Silva");
        assert_eq!(text("a maria e a MARIA CLARA SILVA", Lang::Pt, &d), "A Maria e a Maria Clara Silva");
        let f = format("maria clara silva", Lang::Pt, &d);
        assert_eq!(f.applied, vec!["Maria Clara Silva".to_string()]);
    }

    #[test]
    fn snippet_before_punctuation() {
        let d = [snippet("my email address", "hello@example.com")];
        assert_eq!(
            text("Meu contato é my email address.", Lang::Pt, &d),
            "Meu contato é hello@example.com."
        );
        assert_eq!(text("My email address", Lang::En, &d), "hello@example.com");
    }

    #[test]
    fn replacement_text_is_not_rewritten_by_other_entries() {
        let d = [snippet("assinatura", "Abs, btw"), repl("btw", "by the way")];
        assert_eq!(text("coloque a assinatura", Lang::Pt, &d), "Coloque a Abs, btw");
    }

    #[test]
    fn accents_match_ignoring_case() {
        let d = [word("São Paulo")];
        assert_eq!(text("moro em SÃO PAULO", Lang::Pt, &d), "Moro em São Paulo");
    }

    #[test]
    fn initial_prompt_lists_words() {
        let d = [word("Wispr Flow"), repl("btw", "by the way"), word("Marina"), snippet("sig", "Abs")];
        assert_eq!(initial_prompt(&d), "Wispr Flow, Marina");
        assert_eq!(initial_prompt(&[]), "");
    }

    #[test]
    fn counts_words() {
        assert_eq!(count_words("Olá, mundo — tudo bem?"), 4);
        assert_eq!(count_words(""), 0);
    }
}
