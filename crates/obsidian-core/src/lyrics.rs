use serde::{Deserialize, Serialize};

pub const MIN_GAP_MS: u64 = 4000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LyricsWord {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LyricsLine {
    pub time_ms: u64,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricsWord>,
    #[serde(default)]
    pub sung_until_ms: Option<u64>,
    #[serde(default)]
    pub translated_text: Option<String>,
    #[serde(default)]
    pub is_background: bool,
}

impl LyricsLine {
    pub fn new(time_ms: u64, text: impl Into<String>) -> Self {
        Self {
            time_ms,
            text: text.into(),
            words: Vec::new(),
            sung_until_ms: None,
            translated_text: None,
            is_background: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LyricsResult {
    pub source: String,
    pub source_label: String,
    pub lines: Vec<LyricsLine>,
    #[serde(default)]
    pub from_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LyricsSourceState {
    pub source: String,
    pub state: LyricsSourceStateKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LyricsSourceStateKind {
    Pending,
    Found,
    Empty,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LyricsFetchResponse {
    pub result: Option<LyricsResult>,
    pub provider_states: Vec<LyricsSourceState>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LyricsSourceDef {
    pub key: &'static str,
    pub label: &'static str,
    pub detail: &'static str,
    pub word_synced: bool,
    pub hidden: bool,
}

/// Port of Android `LyricsSource.kt`: the databases the lyrics engine can ask, in order.
pub const LYRICS_SOURCES: [LyricsSourceDef; 16] = [
    LyricsSourceDef {
        key: "LRC_RED",
        label: "lrc.red",
        detail: "Syllable-synced timings by recording",
        word_synced: true,
        hidden: false,
    },
    LyricsSourceDef {
        key: "BINI_LYRICS",
        label: "BiniLyrics",
        detail: "Syllable-synced timings, matched on the recording itself",
        word_synced: true,
        hidden: false,
    },
    LyricsSourceDef {
        key: "BETTER_LYRICS",
        label: "BetterLyrics",
        detail: "Syllable timings, word by word",
        word_synced: true,
        hidden: false,
    },
    LyricsSourceDef {
        key: "BETTER_LYRICS_PORTATO",
        label: "BetterLyrics Portato",
        detail: "QQ Music karaoke timings through BetterLyrics",
        word_synced: true,
        hidden: false,
    },
    LyricsSourceDef {
        key: "PAXSENIX",
        label: "PaxSenix",
        detail: "Syllable timings through the keyless provider",
        word_synced: true,
        hidden: false,
    },
    LyricsSourceDef {
        key: "PAXSENIX_SPOTIFY",
        label: "PaxSenix: Spotify",
        detail: "Spotify lyrics with PaxSenix fallback; API key required",
        word_synced: false,
        hidden: false,
    },
    LyricsSourceDef {
        key: "PAXSENIX_MUSIXMATCH",
        label: "PaxSenix: Musixmatch",
        detail: "Musixmatch timings with PaxSenix fallback; API key required",
        word_synced: true,
        hidden: false,
    },
    LyricsSourceDef {
        key: "LYRICS_PLUS",
        label: "LyricsPlus",
        detail: "Syllable by syllable, on community mirrors",
        word_synced: true,
        hidden: false,
    },
    LyricsSourceDef {
        key: "UNISON",
        label: "Unison",
        detail: "Contributed by listeners, so it has what nobody licensed",
        word_synced: true,
        hidden: false,
    },
    LyricsSourceDef {
        key: "YOUTUBE_TRANSCRIPT",
        label: "YouTube captions",
        detail: "Timed captions matched to the exact playing video",
        word_synced: false,
        hidden: false,
    },
    LyricsSourceDef {
        key: "YOUTUBE_MUSIC",
        label: "YouTube Music",
        detail: "Plain lyrics from the playing video's Lyrics tab",
        word_synced: false,
        hidden: false,
    },
    LyricsSourceDef {
        key: "MEGALOBIZ",
        label: "Megalobiz",
        detail: "Community-made, whole-line LRC",
        word_synced: false,
        hidden: true,
    },
    LyricsSourceDef {
        key: "KUGOU",
        label: "KuGou",
        detail: "Whole lines, strong outside the English catalogue",
        word_synced: false,
        hidden: false,
    },
    LyricsSourceDef {
        key: "LRCLIB",
        label: "LRCLIB",
        detail: "Whole lines only, and always up",
        word_synced: false,
        hidden: false,
    },
    LyricsSourceDef {
        key: "MUSIXMATCH",
        label: "Musixmatch",
        detail: "Whole lines, from the biggest lyrics database there is",
        word_synced: false,
        hidden: false,
    },
    LyricsSourceDef {
        key: "GENIUS",
        label: "Genius",
        detail: "Plain text fallback, massive web catalogue",
        word_synced: false,
        hidden: false,
    },
];

pub const OFFERED_LYRICS_SOURCES: [LyricsSourceDef; 15] = [
    LYRICS_SOURCES[0],
    LYRICS_SOURCES[1],
    LYRICS_SOURCES[2],
    LYRICS_SOURCES[3],
    LYRICS_SOURCES[4],
    LYRICS_SOURCES[5],
    LYRICS_SOURCES[6],
    LYRICS_SOURCES[7],
    LYRICS_SOURCES[8],
    LYRICS_SOURCES[9],
    LYRICS_SOURCES[10],
    LYRICS_SOURCES[12],
    LYRICS_SOURCES[13],
    LYRICS_SOURCES[14],
    LYRICS_SOURCES[15],
];

pub fn lyrics_source_def(key: &str) -> Option<LyricsSourceDef> {
    LYRICS_SOURCES
        .iter()
        .find(|s| s.key.eq_ignore_ascii_case(key))
        .copied()
}

pub fn lyrics_source_label(key: &str) -> &str {
    lyrics_source_def(key).map(|d| d.label).unwrap_or(key)
}

pub fn default_lyrics_order() -> Vec<String> {
    LYRICS_SOURCES.iter().map(|s| s.key.to_string()).collect()
}

/// Port of Android `LyricLine.kt`, `SyllableRuns.kt` and `LyricGaps.kt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedRun {
    pub start_ms: u64,
    pub end_ms: u64,
    pub raw: String,
}

fn is_unspaced_script(ch: Option<char>) -> bool {
    let Some(ch) = ch else { return false };
    let code = ch as u32;
    (0x3400..=0x9fff).contains(&code)
        || (0x3040..=0x30ff).contains(&code)
        || (0x3000..=0x303f).contains(&code)
        || (0xff00..=0xffef).contains(&code)
        || (0x0e00..=0x0e7f).contains(&code)
}

/// Glues timed runs into words, keeping runs as the parts of each word and using whitespace in
/// the raw run text to decide where one word ends.
pub fn words_from_runs(runs: &[TimedRun], spacing_is_explicit: bool) -> Vec<LyricsWord> {
    let glue = spacing_is_explicit
        || runs
            .iter()
            .any(|r| r.raw.chars().any(|c| c.is_whitespace()));
    let mut words: Vec<LyricsWord> = Vec::new();
    let mut current = String::new();
    let mut start: u64 = 0;
    let mut end: u64 = 0;

    let flush =
        |current: &mut String, start: &mut u64, end: &mut u64, words: &mut Vec<LyricsWord>| {
            if !current.is_empty() {
                words.push(LyricsWord {
                    start_ms: *start,
                    end_ms: (*start).max(*end),
                    text: std::mem::take(current),
                });
            }
            current.clear();
        };

    for run in runs {
        let content = run.raw.trim();
        if content.is_empty() {
            flush(&mut current, &mut start, &mut end, &mut words);
            continue;
        }
        let first = run.raw.chars().next();
        let last = current.chars().last();
        let joins = glue
            && !current.is_empty()
            && !first.map(|c| c.is_whitespace()).unwrap_or(false)
            && !is_unspaced_script(last)
            && !is_unspaced_script(content.chars().next());
        if !joins {
            flush(&mut current, &mut start, &mut end, &mut words);
        }
        if current.is_empty() {
            start = run.start_ms;
            end = run.start_ms;
        }
        current.push_str(content);
        let run_end = run.start_ms.max(run.end_ms);
        end = end.max(run_end);
        if !glue
            || run
                .raw
                .chars()
                .last()
                .map(|c| c.is_whitespace())
                .unwrap_or(false)
        {
            flush(&mut current, &mut start, &mut end, &mut words);
        }
    }
    flush(&mut current, &mut start, &mut end, &mut words);
    words
}

pub fn is_gap(line: &LyricsLine) -> bool {
    line.text.trim().is_empty() && line.words.is_empty()
}

pub fn line_end_ms(line: &LyricsLine) -> u64 {
    let last_word = line.words.last();
    let lead = match last_word {
        Some(w) => w.end_ms,
        None => line.sung_until_ms.unwrap_or(line.time_ms),
    };
    lead.max(line.time_ms)
}

pub fn has_known_end(line: &LyricsLine) -> bool {
    !line.words.is_empty() || line.sung_until_ms.is_some()
}

pub fn is_word_synced(line: &LyricsLine) -> bool {
    !line.words.is_empty()
}

/// Marks instrumental stretches with blank lines.
pub fn with_instrumental_gaps(lines: &[LyricsLine]) -> Vec<LyricsLine> {
    if lines.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if lines[0].time_ms >= MIN_GAP_MS {
        out.push(LyricsLine::new(0, ""));
    }
    for (index, line) in lines.iter().enumerate() {
        out.push(line.clone());
        let Some(next) = lines.get(index + 1) else {
            continue;
        };
        if !has_known_end(line) {
            continue;
        }
        let end = line_end_ms(line);
        let silence = next.time_ms.saturating_sub(end);
        if silence >= MIN_GAP_MS && end > line.time_ms {
            out.push(LyricsLine::new(end, ""));
        }
    }
    out
}

/// Returns the index of the line active at `position_ms` (last line with timeMs <= positionMs).
pub fn active_line_index(lines: &[LyricsLine], position_ms: u64) -> isize {
    let mut lo: isize = 0;
    let mut hi: isize = lines.len() as isize - 1;
    let mut ans: isize = -1;
    while lo <= hi {
        let mid = (lo + hi) >> 1;
        if lines[mid as usize].time_ms <= position_ms {
            ans = mid;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    ans
}

/// How many characters of a line/word have been sung at `position_ms`.
pub fn revealed_chars(line: &LyricsLine, position_ms: u64) -> usize {
    let text_len = line.text.chars().count();
    if line.words.is_empty() {
        return if position_ms >= line.time_ms {
            text_len
        } else {
            0
        };
    }
    if position_ms < line.time_ms {
        return 0;
    }
    let mut count: f64 = 0.0;
    for (i, word) in line.words.iter().enumerate() {
        if position_ms <= word.start_ms {
            break;
        }
        if i > 0 {
            count += 1.0;
        }
        let word_len = word.text.chars().count() as f64;
        if position_ms >= word.end_ms {
            count += word_len;
        } else {
            let span = (word.end_ms.saturating_sub(word.start_ms)).max(1) as f64;
            count += ((position_ms - word.start_ms) as f64 / span) * word_len;
            break;
        }
    }
    count.min(text_len as f64).max(0.0).floor() as usize
}

fn bracket_start(text: &str) -> Option<usize> {
    if !text.ends_with(')') {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut depth = 0i32;
    for i in (0..chars.len()).rev() {
        match chars[i] {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    return if i > 0 { Some(i) } else { None };
                }
            }
            _ => {}
        }
    }
    None
}

fn index_of_word_starting_at(words: &[LyricsWord], offset: usize) -> Option<usize> {
    let mut at = 0usize;
    for (i, word) in words.iter().enumerate() {
        if at == offset {
            return Some(i);
        }
        if at > offset {
            return None;
        }
        at += word.text.chars().count() + 1;
    }
    None
}

/// Pulls a trailing bracketed answering vocal out of a line and emits it as a following
/// background line.
pub fn with_background_vocals(lines: &[LyricsLine]) -> Vec<LyricsLine> {
    let mut out = Vec::new();
    for original in lines {
        if is_gap(original) {
            out.push(original.clone());
            continue;
        }
        let chars: Vec<char> = original.text.chars().collect();
        let Some(open) = bracket_start(&original.text) else {
            out.push(original.clone());
            continue;
        };
        let lead: String = chars[..open].iter().collect();
        let lead = lead.trim_end().to_string();
        let backing: String = chars[open..].iter().collect();
        let backing = backing.trim().to_string();
        if lead.is_empty() || !backing.chars().any(|c| c.is_alphanumeric()) {
            out.push(original.clone());
            continue;
        }
        if original.words.is_empty() {
            let mut main = original.clone();
            main.text = lead;
            let mut bg = LyricsLine::new(original.time_ms, backing);
            bg.is_background = true;
            bg.sung_until_ms = original.sung_until_ms;
            out.push(main);
            out.push(bg);
            continue;
        }
        let Some(split) = index_of_word_starting_at(&original.words, open) else {
            out.push(original.clone());
            continue;
        };
        if split == 0 {
            out.push(original.clone());
            continue;
        }
        let backing_words = original.words[split..].to_vec();
        let mut main = original.clone();
        main.text = lead;
        main.words = original.words[..split].to_vec();
        let mut bg = LyricsLine::new(
            backing_words
                .first()
                .map(|w| w.start_ms)
                .unwrap_or(original.time_ms),
            backing,
        );
        bg.words = backing_words;
        bg.is_background = true;
        out.push(main);
        out.push(bg);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyrics_source_list_matches_android_keys_and_order() {
        assert_eq!(LYRICS_SOURCES.len(), 16);
        assert_eq!(OFFERED_LYRICS_SOURCES.len(), 15);
        assert_eq!(LYRICS_SOURCES[0].key, "LRC_RED");
        assert_eq!(LYRICS_SOURCES[15].key, "GENIUS");
        assert!(LYRICS_SOURCES[11].hidden);
        assert_eq!(lyrics_source_label("LRCLIB"), "LRCLIB");
        assert_eq!(default_lyrics_order().len(), 16);
    }

    #[test]
    fn words_from_runs_glues_and_splits_on_whitespace() {
        let runs = vec![
            TimedRun {
                start_ms: 0,
                end_ms: 200,
                raw: "Hel".into(),
            },
            TimedRun {
                start_ms: 200,
                end_ms: 400,
                raw: "lo ".into(),
            },
            TimedRun {
                start_ms: 400,
                end_ms: 700,
                raw: "world".into(),
            },
        ];
        let words = words_from_runs(&runs, false);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Hello");
        assert_eq!(words[0].start_ms, 0);
        assert_eq!(words[0].end_ms, 400);
        assert_eq!(words[1].text, "world");
        assert_eq!(words[1].start_ms, 400);
    }

    #[test]
    fn words_from_runs_keeps_cjk_runs_as_separate_words() {
        let runs = vec![
            TimedRun {
                start_ms: 0,
                end_ms: 100,
                raw: "你".into(),
            },
            TimedRun {
                start_ms: 100,
                end_ms: 200,
                raw: "好".into(),
            },
        ];
        let words = words_from_runs(&runs, false);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "你");
        assert_eq!(words[1].text, "好");
    }

    #[test]
    fn instrumental_gaps_are_inserted_around_long_silence() {
        let lines = vec![
            {
                let mut l = LyricsLine::new(1_000, "first");
                l.sung_until_ms = Some(2_000);
                l
            },
            LyricsLine::new(7_000, "second"),
        ];
        let out = with_instrumental_gaps(&lines);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].text, "first");
        assert_eq!(out[1].time_ms, 2_000);
        assert_eq!(out[1].text, "");
        assert_eq!(out[2].text, "second");
    }

    #[test]
    fn instrumental_gaps_add_opening_gap_when_first_line_is_late() {
        let lines = vec![LyricsLine::new(5_000, "late")];
        let out = with_instrumental_gaps(&lines);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].time_ms, 0);
        assert!(out[0].text.is_empty());
    }

    #[test]
    fn active_line_index_finds_last_line_at_or_before_position() {
        let lines = vec![
            LyricsLine::new(0, "a"),
            LyricsLine::new(1_000, "b"),
            LyricsLine::new(2_000, "c"),
        ];
        assert_eq!(active_line_index(&lines, 0), 0);
        assert_eq!(active_line_index(&lines, 999), 0);
        assert_eq!(active_line_index(&lines, 1_000), 1);
        assert_eq!(active_line_index(&lines, 5_000), 2);
    }

    #[test]
    fn revealed_chars_interpolates_word_progress() {
        let line = LyricsLine {
            time_ms: 0,
            text: "ab cd".into(),
            words: vec![
                LyricsWord {
                    start_ms: 0,
                    end_ms: 1000,
                    text: "ab".into(),
                },
                LyricsWord {
                    start_ms: 1000,
                    end_ms: 2000,
                    text: "cd".into(),
                },
            ],
            sung_until_ms: None,
            translated_text: None,
            is_background: false,
        };
        assert_eq!(revealed_chars(&line, 500), 1);
        assert_eq!(revealed_chars(&line, 1000), 2);
        assert_eq!(revealed_chars(&line, 1500), 4);
        assert_eq!(revealed_chars(&line, 2500), 5);
    }

    #[test]
    fn background_vocal_is_split_into_its_own_line() {
        let lines = vec![LyricsLine::new(1000, "Hello (world)")];
        let out = with_background_vocals(&lines);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text, "Hello");
        assert_eq!(out[1].text, "(world)");
        assert!(out[1].is_background);
    }
}
