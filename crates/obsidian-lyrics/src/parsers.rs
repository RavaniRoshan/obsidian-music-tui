use obsidian_core::lyrics::{words_from_runs, TimedRun};
use obsidian_core::{with_instrumental_gaps, LyricsLine, LyricsWord, MIN_GAP_MS};
use regex::Regex;
use std::sync::OnceLock;

const WORD_STAMP_PATTERN: &str = r"<(\d{1,3}):(\d{2})[.:](\d{2,3})>";
const STAMP_FROM_START_PATTERN: &str = r"^\[(\d{1,3}):(\d{2})[.:](\d{2,3})\]";

pub const ENHANCED_TAIL_MS: u64 = 800;

// ── Timestamp helpers ─────────────────────────────────────────────────────

pub fn stamp_to_ms(minutes: &str, seconds: &str, fraction: &str) -> u64 {
    let min: u64 = minutes.parse().unwrap_or(0);
    let sec: u64 = seconds.parse().unwrap_or(0);
    let frac_ms: u64 = match fraction.len() {
        3 => fraction.parse().unwrap_or(0),
        2 => fraction.parse::<u64>().unwrap_or(0) * 10,
        1 => fraction.parse::<u64>().unwrap_or(0) * 100,
        _ => 0,
    };
    min * 60_000 + sec * 1000 + frac_ms
}

fn word_stamp_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(WORD_STAMP_PATTERN).unwrap())
}

fn stamp_from_start_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(STAMP_FROM_START_PATTERN).unwrap())
}

pub fn parse_words_from_body(body: &str) -> Vec<LyricsWord> {
    let re = word_stamp_regex();
    let marks: Vec<(u64, usize, usize)> = re
        .captures_iter(body)
        .filter_map(|caps| {
            let whole = caps.get(0)?;
            let start = stamp_to_ms(
                caps.get(1)?.as_str(),
                caps.get(2)?.as_str(),
                caps.get(3)?.as_str(),
            );
            Some((start, whole.start(), whole.end()))
        })
        .collect();
    if marks.is_empty() {
        return Vec::new();
    }
    let runs: Vec<TimedRun> = marks
        .iter()
        .enumerate()
        .map(|(i, mark)| {
            let next = marks.get(i + 1);
            let until = next.map(|n| n.1).unwrap_or(body.len());
            TimedRun {
                start_ms: mark.0,
                end_ms: next.map(|n| n.0).unwrap_or(mark.0),
                raw: body[mark.2..until].to_string(),
            }
        })
        .collect();
    words_from_runs(&runs, false)
}

/// Port of `LrcLib.parseLrc`: parses `[mm:ss.xx]` LRC with optional inline word stamps.
pub fn parse_lrc(lrc: &str) -> Vec<LyricsLine> {
    if lrc.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<LyricsLine> = Vec::new();
    let leading = stamp_from_start_regex();
    let word_re = word_stamp_regex();
    for raw_line in lrc.split('\n') {
        let line = raw_line.trim_end_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        let mut stamps: Vec<u64> = Vec::new();
        let mut rest = line.to_string();
        while let Some(caps) = leading.captures(&rest) {
            let whole = caps.get(0).unwrap();
            stamps.push(stamp_to_ms(
                caps.get(1).unwrap().as_str(),
                caps.get(2).unwrap().as_str(),
                caps.get(3).unwrap().as_str(),
            ));
            rest = rest[whole.end()..].to_string();
        }
        if stamps.is_empty() {
            continue;
        }
        let mut body = rest;
        if let Some(stripped) = body.strip_prefix("<R>") {
            body = stripped.to_string();
        }
        let words = parse_words_from_body(&body);
        let text = word_re.replace_all(&body, "").trim().to_string();
        for time_ms in stamps {
            all.push(LyricsLine {
                time_ms,
                text: text.clone(),
                words: words.clone(),
                sung_until_ms: None,
                translated_text: None,
                is_background: false,
            });
        }
    }
    all.sort_by_key(|l| l.time_ms);

    let kept: Vec<LyricsLine> = all
        .iter()
        .enumerate()
        .filter(|(index, line)| {
            if !line.text.is_empty() {
                return true;
            }
            match all.get(index + 1) {
                Some(next) => next.time_ms.saturating_sub(line.time_ms) >= MIN_GAP_MS,
                None => true,
            }
        })
        .map(|(_, line)| line.clone())
        .collect();
    if let Some(first) = kept.first() {
        if !first.text.is_empty() && first.time_ms >= MIN_GAP_MS {
            let mut out = vec![LyricsLine::new(0, "")];
            out.extend(kept);
            return out;
        }
    }
    kept
}

// ── Enhanced LRC (A2) ────────────────────────────────────────────────────

pub fn decode_entities(text: &str) -> String {
    if text.is_empty() || !text.contains('&') {
        return text.to_string();
    }
    static HEX: OnceLock<Regex> = OnceLock::new();
    static DEC: OnceLock<Regex> = OnceLock::new();
    let hex = HEX.get_or_init(|| Regex::new(r"&#x([0-9a-fA-F]+);").unwrap());
    let dec = DEC.get_or_init(|| Regex::new(r"&#(\d+);").unwrap());
    let mut out = hex
        .replace_all(text, |caps: &regex::Captures| {
            u32::from_str_radix(&caps[1], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        })
        .to_string();
    out = dec
        .replace_all(&out, |caps: &regex::Captures| {
            caps[1]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        })
        .to_string();
    out = out.replace("&apos;", "'");
    out = out.replace("&quot;", "\"");
    out = out.replace("&nbsp;", " ");
    out = out.replace("&lt;", "<");
    out = out.replace("&gt;", ">");
    out.replace("&amp;", "&")
}

/// Port of `EnhancedLrc.parse`: LRC where each word has a `<mm:ss.xx>` stamp.
pub fn parse_enhanced_lrc(lrc: &str) -> Vec<LyricsLine> {
    if lrc.is_empty() {
        return Vec::new();
    }
    static ENHANCED_LINE: OnceLock<Regex> = OnceLock::new();
    static ENHANCED_WORD: OnceLock<Regex> = OnceLock::new();
    let line_re = ENHANCED_LINE
        .get_or_init(|| Regex::new(r"^\[(\d{1,3}):(\d{2})[.:](\d{2,3})\](.*)$").unwrap());
    let word_re = ENHANCED_WORD
        .get_or_init(|| Regex::new(r"<(\d{1,3}):(\d{2})[.:](\d{2,3})>([^<]*)").unwrap());

    struct Row {
        time_ms: u64,
        words: Vec<(u64, String)>,
        plain: String,
    }
    let mut rows: Vec<Row> = Vec::new();
    for raw_line in lrc.split('\n') {
        let trimmed = raw_line.trim_end_matches('\r').trim();
        let Some(caps) = line_re.captures(trimmed) else {
            continue;
        };
        let time_ms = stamp_to_ms(&caps[1], &caps[2], &caps[3]);
        let body = caps.get(4).map(|m| m.as_str()).unwrap_or("");
        let words: Vec<(u64, String)> = word_re
            .captures_iter(body)
            .map(|wc| (stamp_to_ms(&wc[1], &wc[2], &wc[3]), wc[4].to_string()))
            .collect();
        rows.push(Row {
            time_ms,
            words,
            plain: body.trim().to_string(),
        });
    }
    rows.sort_by_key(|r| r.time_ms);
    if !rows.iter().any(|r| !r.words.is_empty()) {
        return Vec::new();
    }

    let mut out: Vec<LyricsLine> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if row.words.is_empty() {
            let text = decode_entities(&row.plain);
            if !text.is_empty() {
                out.push(LyricsLine::new(row.time_ms, text));
            }
            continue;
        }
        let last_word_start = row.words.last().map(|w| w.0).unwrap_or(row.time_ms);
        let line_end = rows
            .get(index + 1)
            .map(|r| r.time_ms)
            .unwrap_or(last_word_start + ENHANCED_TAIL_MS);
        let runs: Vec<TimedRun> = row
            .words
            .iter()
            .enumerate()
            .map(|(i, (start, text))| TimedRun {
                start_ms: *start,
                end_ms: row.words.get(i + 1).map(|w| w.0).unwrap_or(line_end),
                raw: decode_entities(text),
            })
            .collect();
        let words = words_from_runs(&runs, false);
        if words.is_empty() {
            continue;
        }
        let text = words
            .iter()
            .map(|w| w.text.clone())
            .collect::<Vec<_>>()
            .join(" ");
        out.push(LyricsLine {
            time_ms: row.time_ms.min(words[0].start_ms),
            text,
            words,
            sung_until_ms: None,
            translated_text: None,
            is_background: false,
        });
    }
    with_instrumental_gaps(&out)
}

// ── TTML ──────────────────────────────────────────────────────────────────

pub fn ttml_time(value: Option<&str>) -> Option<u64> {
    let raw = value.unwrap_or("").trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(ms_str) = raw.strip_suffix("ms") {
        let n: f64 = ms_str.trim().parse().ok()?;
        if !n.is_finite() {
            return None;
        }
        return Some(n.round() as u64);
    }
    let stripped = raw.strip_suffix('s').unwrap_or(raw);
    let parts: Vec<&str> = stripped.split(':').collect();
    let seconds: f64 = match parts.len() {
        1 => parts[0].trim().parse().ok()?,
        2 => {
            let m: f64 = parts[0].trim().parse().ok()?;
            let s: f64 = parts[1].trim().parse().ok()?;
            m * 60.0 + s
        }
        3 => {
            let h: f64 = parts[0].trim().parse().ok()?;
            let m: f64 = parts[1].trim().parse().ok()?;
            let s: f64 = parts[2].trim().parse().ok()?;
            h * 3600.0 + m * 60.0 + s
        }
        _ => return None,
    };
    if !seconds.is_finite() {
        return None;
    }
    Some((seconds * 1000.0).round() as u64)
}

#[derive(Debug, Clone)]
enum TtmlPiece {
    Text(String),
    Timed {
        text: String,
        start_ms: u64,
        end_ms: u64,
    },
}

fn inject_ttml_namespaces(ttml: &str) -> String {
    let Some(tt_pos) = ttml.to_lowercase().find("<tt") else {
        return ttml.to_string();
    };
    let after = &ttml[tt_pos..];
    let Some(gt) = after.find('>') else {
        return ttml.to_string();
    };
    let tag = &after[..gt];
    let mut additions = String::new();
    if !tag.to_lowercase().contains("xmlns:ttm") {
        additions.push_str(" xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\"");
    }
    let insert_at = if tag.ends_with('/') { gt - 1 } else { gt };
    format!(
        "{}{}{}",
        &ttml[..tt_pos + insert_at],
        additions,
        &ttml[tt_pos + insert_at..]
    )
}

fn attr_of(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    node.attributes()
        .find(|a| a.name().eq_ignore_ascii_case(name))
        .map(|a| a.value().to_string())
}

fn collect_text(node: roxmltree::Node<'_, '_>, out: &mut String) {
    for child in node.children() {
        if child.is_text() {
            if let Some(t) = child.text() {
                out.push_str(t);
            }
        } else if child.is_element() {
            collect_text(child, out);
        }
    }
}

fn has_element_child(node: roxmltree::Node<'_, '_>) -> bool {
    node.children().any(|c| c.is_element())
}

fn collect_ttml_pieces(
    node: roxmltree::Node<'_, '_>,
    out: &mut Vec<TtmlPiece>,
    backing: &mut Vec<TtmlPiece>,
    in_backing: bool,
) {
    for child in node.children() {
        if child.is_text() {
            if let Some(t) = child.text() {
                if in_backing {
                    backing.push(TtmlPiece::Text(t.to_string()));
                } else {
                    out.push(TtmlPiece::Text(t.to_string()));
                }
            }
            continue;
        }
        if !child.is_element() {
            continue;
        }
        let tag = child.tag_name().name().to_lowercase();
        if tag != "span" {
            collect_ttml_pieces(child, out, backing, in_backing);
            continue;
        }
        let role = attr_of(child, "role").unwrap_or_default().to_lowercase();
        if role == "x-translation" || role == "x-roman" {
            continue;
        }
        let begin = attr_of(child, "begin").and_then(|v| ttml_time(Some(&v)));
        let end = attr_of(child, "end").and_then(|v| ttml_time(Some(&v)));
        let child_backing = in_backing || role == "x-bg";
        if begin.is_some() && end.is_some() && !has_element_child(child) {
            let mut text = String::new();
            collect_text(child, &mut text);
            let piece = TtmlPiece::Timed {
                text,
                start_ms: begin.unwrap_or(0),
                end_ms: end.unwrap_or(0),
            };
            if child_backing {
                backing.push(piece);
            } else {
                out.push(piece);
            }
        } else {
            collect_ttml_pieces(child, out, backing, child_backing);
        }
    }
}

fn merge_ttml_words(pieces: &[TtmlPiece]) -> Vec<LyricsWord> {
    let mut words: Vec<LyricsWord> = Vec::new();
    let mut current = String::new();
    let mut start: u64 = 0;
    let mut end: u64 = 0;
    let mut timed = false;
    let flush = |current: &mut String,
                 start: u64,
                 end: u64,
                 timed: &mut bool,
                 words: &mut Vec<LyricsWord>| {
        let text = current.trim().to_string();
        current.clear();
        if !text.is_empty() && *timed {
            words.push(LyricsWord {
                start_ms: start,
                end_ms: end,
                text,
            });
        }
        *timed = false;
    };
    for piece in pieces {
        match piece {
            TtmlPiece::Text(text) => {
                if text.trim().is_empty() {
                    flush(&mut current, start, end, &mut timed, &mut words);
                } else if timed {
                    current.push_str(text);
                }
            }
            TtmlPiece::Timed {
                text,
                start_ms,
                end_ms,
            } => {
                if text.trim().is_empty() {
                    continue;
                }
                if text.starts_with(char::is_whitespace) {
                    flush(&mut current, start, end, &mut timed, &mut words);
                }
                if current.is_empty() {
                    start = *start_ms;
                }
                current.push_str(text.trim());
                end = *end_ms;
                timed = true;
                if text.ends_with(char::is_whitespace) {
                    flush(&mut current, start, end, &mut timed, &mut words);
                }
            }
        }
    }
    flush(&mut current, start, end, &mut timed, &mut words);
    words
}

/// Port of `TtmlLyrics.parse`: word-timed TTML (Apple Music style).
pub fn parse_ttml(ttml: &str) -> Vec<LyricsLine> {
    if ttml.is_empty() {
        return Vec::new();
    }
    let injected_storage: String;
    let doc = match roxmltree::Document::parse(ttml) {
        Ok(doc) => doc,
        Err(_) => {
            injected_storage = inject_ttml_namespaces(ttml);
            match roxmltree::Document::parse(&injected_storage) {
                Ok(doc) => doc,
                Err(_) => return Vec::new(),
            }
        }
    };
    let paragraphs: Vec<roxmltree::Node<'_, '_>> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("p"))
        .collect();
    if paragraphs.is_empty() {
        return Vec::new();
    }
    let mut sung: Vec<LyricsLine> = Vec::new();
    for para in paragraphs {
        let role = attr_of(para, "role").unwrap_or_default().to_lowercase();
        if role == "x-translation" || role == "x-roman" {
            continue;
        }
        let mut pieces: Vec<TtmlPiece> = Vec::new();
        let mut backing: Vec<TtmlPiece> = Vec::new();
        collect_ttml_pieces(para, &mut pieces, &mut backing, role == "x-bg");
        let words = merge_ttml_words(&pieces);
        let background_words = merge_ttml_words(&backing);

        let begin = attr_of(para, "begin").and_then(|v| ttml_time(Some(&v)));
        let end = attr_of(para, "end").and_then(|v| ttml_time(Some(&v)));

        if words.is_empty() {
            let mut text = String::new();
            collect_text(para, &mut text);
            let text = text.trim().to_string();
            if text.is_empty() || begin.is_none() {
                continue;
            }
            let begin = begin.unwrap();
            let sung_until = end.filter(|e| *e > begin);
            let mut line = LyricsLine::new(begin, text);
            line.sung_until_ms = sung_until;
            line.is_background = role == "x-bg";
            sung.push(line);
            continue;
        }
        let line_time = match begin {
            Some(b) => b.min(words[0].start_ms),
            None => words[0].start_ms,
        };
        let text = words
            .iter()
            .map(|w| w.text.clone())
            .collect::<Vec<_>>()
            .join(" ");
        let mut line = LyricsLine {
            time_ms: line_time,
            text,
            words,
            sung_until_ms: None,
            translated_text: None,
            is_background: role == "x-bg",
        };
        sung.push(line.clone());
        if !background_words.is_empty() {
            let bg_text = background_words
                .iter()
                .map(|w| w.text.clone())
                .collect::<Vec<_>>()
                .join(" ");
            line.time_ms = background_words[0].start_ms;
            line.text = bg_text;
            line.words = background_words;
            line.is_background = true;
            sung.push(line);
        }
    }
    sung.sort_by_key(|l| l.time_ms);
    with_instrumental_gaps(&sung)
}

// ── Karaoke LRC (QQ/QRC / NetEase YRC) ──────────────────────────────────

pub fn lyric_content_of(raw: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r#"(?i)LyricContent\s*=\s*"([^"]*)""#).unwrap());
    match re.captures(raw) {
        Some(caps) => decode_entities(&caps[1]),
        None => raw.to_string(),
    }
}

pub fn looks_like_karaoke(raw: &str) -> bool {
    static LINE: OnceLock<Regex> = OnceLock::new();
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    static SUFFIX: OnceLock<Regex> = OnceLock::new();
    let line_re = LINE.get_or_init(|| Regex::new(r"^\[(\d{1,8}),(\d{1,8})\](.*)$").unwrap());
    let prefix =
        PREFIX.get_or_init(|| Regex::new(r"\((\d{1,8}),(\d{1,8})(?:,\d{1,8})?\)([^()]*)").unwrap());
    let suffix =
        SUFFIX.get_or_init(|| Regex::new(r"([^()]*)\((\d{1,8}),(\d{1,8})(?:,\d{1,8})?\)").unwrap());
    lyric_content_of(raw).split('\n').any(|raw_line| {
        let trimmed = raw_line.trim_end_matches('\r').trim();
        let Some(caps) = line_re.captures(trimmed) else {
            return false;
        };
        let body = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        prefix.is_match(body) || suffix.is_match(body)
    })
}

pub fn parse_karaoke(raw: &str) -> Vec<LyricsLine> {
    static LINE: OnceLock<Regex> = OnceLock::new();
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    static SUFFIX: OnceLock<Regex> = OnceLock::new();
    static WORD_TIME: OnceLock<Regex> = OnceLock::new();
    let line_re = LINE.get_or_init(|| Regex::new(r"^\[(\d{1,8}),(\d{1,8})\](.*)$").unwrap());
    let prefix =
        PREFIX.get_or_init(|| Regex::new(r"\((\d{1,8}),(\d{1,8})(?:,\d{1,8})?\)([^()]*)").unwrap());
    let suffix =
        SUFFIX.get_or_init(|| Regex::new(r"([^()]*)\((\d{1,8}),(\d{1,8})(?:,\d{1,8})?\)").unwrap());
    let word_time =
        WORD_TIME.get_or_init(|| Regex::new(r"\(\d{1,8},\d{1,8}(?:,\d{1,8})?\)").unwrap());

    let mut rows: Vec<LyricsLine> = Vec::new();
    for source in lyric_content_of(raw).split('\n') {
        let trimmed = source.trim_end_matches('\r').trim();
        let Some(caps) = line_re.captures(trimmed) else {
            continue;
        };
        let line_start: u64 = caps[1].parse().unwrap_or(0);
        let line_duration: u64 = caps[2].parse().unwrap_or(0);
        let body = caps.get(3).map(|m| m.as_str()).unwrap_or("");

        let mut prefixed: Vec<TimedRun> = Vec::new();
        for wc in prefix.captures_iter(body) {
            let start_ms: u64 = wc[1].parse().unwrap_or(0);
            let dur: u64 = wc[2].parse().unwrap_or(0);
            prefixed.push(TimedRun {
                start_ms,
                end_ms: start_ms + dur,
                raw: decode_entities(&wc[3]),
            });
        }
        let prefixed_words = words_from_runs(&prefixed, false);

        let mut suffixed: Vec<TimedRun> = Vec::new();
        for wc in suffix.captures_iter(body) {
            let start_ms: u64 = wc[2].parse().unwrap_or(0);
            let dur: u64 = wc[3].parse().unwrap_or(0);
            suffixed.push(TimedRun {
                start_ms,
                end_ms: start_ms + dur,
                raw: decode_entities(&wc[1]),
            });
        }
        let suffixed_words = words_from_runs(&suffixed, false);

        let len_of =
            |ws: &[LyricsWord]| -> usize { ws.iter().map(|w| w.text.chars().count()).sum() };
        let words = if len_of(&prefixed_words) >= len_of(&suffixed_words) {
            prefixed_words
        } else {
            suffixed_words
        };
        if words.is_empty() {
            continue;
        }
        let text = decode_entities(&word_time.replace_all(body, ""))
            .trim()
            .to_string();
        if text.is_empty() {
            continue;
        }
        rows.push(LyricsLine {
            time_ms: line_start.min(words[0].start_ms),
            text,
            words,
            sung_until_ms: if line_duration > 0 {
                Some(line_start + line_duration)
            } else {
                None
            },
            translated_text: None,
            is_background: false,
        });
    }
    rows.sort_by_key(|l| l.time_ms);
    with_instrumental_gaps(&rows)
}

// ── Provider payload wrapper ─────────────────────────────────────────────

const CONTENT_KEYS: [&str; 13] = [
    "ttml",
    "ttmlContent",
    "lyrics",
    "lrc",
    "content",
    "text",
    "plainLyrics",
    "syncedLyrics",
    "line",
    "lines",
    "lyric",
    "data",
    "result",
];

fn extract_content(element: &serde_json::Value) -> Option<String> {
    use serde_json::Value;
    match element {
        Value::Null => None,
        Value::String(text) => {
            let trimmed = text.trim();
            if let Ok(nested) = serde_json::from_str::<Value>(trimmed) {
                match nested {
                    Value::Null => Some(text.clone()),
                    Value::Object(_) | Value::Array(_) => extract_content(&nested),
                    _ => Some(trimmed.to_string()),
                }
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Number(_) | Value::Bool(_) => None,
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().filter_map(extract_content).collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join("\n"))
            }
        }
        Value::Object(obj) => {
            if obj.get("isError").and_then(|v| v.as_bool()) == Some(true)
                || obj.get("ok").and_then(|v| v.as_bool()) == Some(false)
            {
                return None;
            }
            if let Some(error) = obj.get("error") {
                match error {
                    Value::Null | Value::Bool(false) => {}
                    Value::String(s) if s.is_empty() => {}
                    _ => return None,
                }
            }
            for key in CONTENT_KEYS {
                if let Some(v) = obj.get(key) {
                    if let Some(found) = extract_content(v) {
                        if !found.trim().is_empty() {
                            return Some(found);
                        }
                    }
                }
            }
            if let Some(meta) = obj.get("metadata") {
                if let Some(found) = extract_content(meta) {
                    if !found.trim().is_empty() {
                        return Some(found);
                    }
                }
            }
            if let Some(words) = obj.get("words") {
                if let Some(found) = extract_content(words) {
                    if !found.trim().is_empty() {
                        return Some(found);
                    }
                }
            }
            None
        }
    }
}

pub fn unwrap_provider_payload(raw: &str) -> Option<String> {
    let mut value = raw.replace('\u{FEFF}', "");
    value = value.trim().to_string();
    if value.starts_with("```") {
        let lines: Vec<&str> = value.split('\n').collect();
        let mut inner: Vec<&str> = lines.iter().skip(1).cloned().collect();
        if inner.last().map(|l| l.trim() == "```").unwrap_or(false) {
            inner.pop();
        }
        value = inner.join("\n").trim().to_string();
    }
    if value.is_empty() {
        return None;
    }
    match serde_json::from_str::<serde_json::Value>(&value) {
        Ok(json) => {
            let extracted = extract_content(&json)?;
            let trimmed = extracted.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Err(_) => Some(value),
    }
}

fn unescape_ttml(value: &str) -> String {
    if !value.to_lowercase().contains("&lt;tt") {
        return value.to_string();
    }
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn parse_plain_lyrics(content: &str) -> Vec<LyricsLine> {
    static NO_LYRICS: OnceLock<Regex> = OnceLock::new();
    let re = NO_LYRICS.get_or_init(|| {
        Regex::new(r"(?i)\b(?:lyrics? (?:not found|unavailable)|error)\b").unwrap()
    });
    if re.is_match(content) {
        return Vec::new();
    }
    static HEADER: OnceLock<Regex> = OnceLock::new();
    let header = HEADER.get_or_init(|| Regex::new(r"^\[[A-Za-z]+:.*\]$").unwrap());
    content
        .split('\n')
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .filter(|l| !header.is_match(l))
        .map(|l| LyricsLine::new(0, l))
        .collect()
}

/// Port of `ProviderLyrics.parse`: unwraps JSON envelopes and detects TTML / karaoke / LRC / plain.
pub fn parse_provider_lyrics(raw: &str) -> Option<Vec<LyricsLine>> {
    let unwrapped = unwrap_provider_payload(raw)?;
    let content = unescape_ttml(&unwrapped);
    let lines: Vec<LyricsLine> = if content.to_lowercase().contains("<tt")
        || content.to_lowercase().contains("http://www.w3.org/ns/ttml")
    {
        parse_ttml(&content)
    } else if looks_like_karaoke(&content) {
        parse_karaoke(&content)
    } else if content.trim_start().starts_with('<') {
        Vec::new()
    } else {
        let mut l = parse_enhanced_lrc(&content);
        if l.is_empty() {
            l = parse_lrc(&content);
        }
        if l.is_empty() {
            l = parse_plain_lyrics(&content);
        }
        l
    };
    if lines.iter().any(|l| !l.text.trim().is_empty()) {
        Some(lines)
    } else {
        None
    }
}

// ── Lyrics query cleaning (LyricsQuery.kt) ──────────────────────────────

/// A YouTube title, as a lyrics database would have indexed it.
pub fn for_lyrics_search(title: &str) -> String {
    static PATTERNS: OnceLock<[Regex; 4]> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            Regex::new(r"(?i)\s*[(\[]\s*(feat|ft|featuring|with)\b[^)\]]*[)\]]").unwrap(),
            Regex::new(r"(?i)\s+(feat|ft|featuring)\.?\s+.*$").unwrap(),
            Regex::new(r"(?i)\s*[(\[]\s*(official\s*)?(music\s*)?(video|audio|visuali[sz]er|lyrics?\s*video|lyrics?|m/?v|hd|hq|4k|full\s*song)\s*[)\]]").unwrap(),
            Regex::new(r"(?i)\s*[(\[]\s*official\s*[)\]]").unwrap(),
        ]
    });
    let mut name = title.to_string();
    for pattern in patterns.iter() {
        name = pattern.replace_all(&name, " ").to_string();
    }
    let cleaned = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .trim_end_matches([',', '–', '—', '-'])
        .trim()
        .to_string();
    if cleaned.is_empty() {
        title.trim().to_string()
    } else {
        cleaned
    }
}

pub fn artist_for_lyrics_search(artist: &str) -> String {
    let re = Regex::new(r"\s*-\s*Topic$").unwrap();
    let stripped = re.replace(artist, "").trim().to_string();
    if stripped.is_empty() {
        artist.trim().to_string()
    } else {
        stripped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obsidian_core::lyrics::is_word_synced;

    #[test]
    fn lyrics_query_cleaning_matches_windows() {
        assert_eq!(
            for_lyrics_search("Levitating (feat. DaBaby) [Official Video]"),
            "Levitating"
        );
        assert_eq!(
            for_lyrics_search("Blinding Lights (Official Music Video)"),
            "Blinding Lights"
        );
        assert_eq!(
            for_lyrics_search("Bohemian Rhapsody (Remastered 2011)"),
            "Bohemian Rhapsody (Remastered 2011)"
        );
        assert_eq!(artist_for_lyrics_search("Queen - Topic"), "Queen");
        assert_eq!(artist_for_lyrics_search("The Weeknd"), "The Weeknd");
    }

    const TTML_FIXTURE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
  <head>
    <metadata>
      <ttm:agent xml:id="v1" type="person" />
      <ttm:agent xml:id="v2" type="other" />
    </metadata>
  </head>
  <body>
    <div>
      <p begin="00:05.100" end="00:08.500" ttm:agent="v1">
        <span begin="00:05.100" end="00:05.500">Is </span>
        <span begin="00:05.500" end="00:06.000">this </span>
        <span begin="00:06.000" end="00:07.000">the </span>
        <span begin="00:07.000" end="00:08.500">real </span>
        <span begin="00:07.500" end="00:08.500" ttm:role="x-bg">(Real life)</span>
      </p>
    </div>
  </body>
</tt>"#;

    #[test]
    fn ttml_parses_word_timings_and_background_vocals() {
        let parsed = parse_ttml(TTML_FIXTURE);
        assert!(!parsed.is_empty());
        let line = parsed
            .iter()
            .find(|l| !l.text.trim().is_empty() && !l.is_background)
            .unwrap();
        assert_eq!(line.time_ms, 5100);
        assert!(is_word_synced(line));
        assert_eq!(
            line.words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>(),
            vec!["Is", "this", "the", "real"]
        );
        assert_eq!((line.words[0].start_ms, line.words[0].end_ms), (5100, 5500));
        assert_eq!((line.words[1].start_ms, line.words[1].end_ms), (5500, 6000));
        assert_eq!(line.text, "Is this the real");
        let bg = parsed.iter().find(|l| l.is_background).unwrap();
        assert_eq!(bg.text, "(Real life)");
        assert_eq!(bg.time_ms, 7500);
    }

    #[test]
    fn ttml_parses_plain_timed_paragraphs_without_leading_gap() {
        let parsed = parse_ttml(
            r#"<tt><body><div><p begin="00:01.000" end="00:03.500">Hello world</p></div></body></tt>"#,
        );
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].time_ms, 1000);
        assert_eq!(parsed[0].text, "Hello world");
        assert_eq!(parsed[0].sung_until_ms, Some(3500));
        assert!(parsed[0].words.is_empty());
    }

    #[test]
    fn ttml_skips_translation_and_romanization_paragraphs() {
        let parsed = parse_ttml(
            r#"<tt><body><div>
          <p begin="00:01.000" end="00:02.000">Original line</p>
          <p begin="00:01.000" end="00:02.000" ttm:role="x-translation">Translated line</p>
          <p begin="00:01.000" end="00:02.000" ttm:role="x-roman">Romanized line</p>
        </div></body></tt>"#,
        );
        assert_eq!(
            parsed.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            vec!["Original line"]
        );
    }

    #[test]
    fn ttml_inserts_instrumental_gaps_for_long_silences() {
        let parsed = parse_ttml(
            r#"<tt><body><div>
          <p begin="00:01.000" end="00:02.000">First</p>
          <p begin="00:10.000" end="00:11.000">Second</p>
        </div></body></tt>"#,
        );
        let rendered: Vec<String> = parsed
            .iter()
            .map(|l| format!("{}:{}", l.time_ms, l.text))
            .collect();
        assert_eq!(rendered, vec!["1000:First", "2000:", "10000:Second"]);
    }

    #[test]
    fn ttml_time_formats() {
        assert_eq!(ttml_time(Some("00:05.100")), Some(5100));
        assert_eq!(ttml_time(Some("01:02:03.500")), Some(3_723_500));
        assert_eq!(ttml_time(Some("12.345s")), Some(12345));
        assert_eq!(ttml_time(Some("12345ms")), Some(12345));
        assert_eq!(ttml_time(Some("")), None);
        assert_eq!(ttml_time(Some("abc")), None);
        assert_eq!(ttml_time(None), None);
    }

    #[test]
    fn enhanced_lrc_parses_word_timings() {
        let a2_lrc = "[00:10.20]<00:10.20>Caught <00:10.80>in <00:11.10>a <00:11.50>landslide\n[00:15.00]<00:15.00>No <00:15.50>escape <00:16.00>from <00:16.80>reality";
        let parsed = parse_enhanced_lrc(a2_lrc);
        assert_eq!(parsed.iter().filter(|l| !l.text.is_empty()).count(), 2);
        let first = parsed.iter().find(|l| !l.text.is_empty()).unwrap();
        assert_eq!(first.time_ms, 10200);
        assert_eq!(first.words.len(), 4);
        assert_eq!(
            first.words[0],
            LyricsWord {
                start_ms: 10200,
                end_ms: 10800,
                text: "Caught".into()
            }
        );
        assert_eq!(first.text, "Caught in a landslide");
        assert_eq!(
            first.words[3],
            LyricsWord {
                start_ms: 11500,
                end_ms: 15000,
                text: "landslide".into()
            }
        );
        assert!(parse_enhanced_lrc("[00:10.00]plain line").is_empty());
    }

    #[test]
    fn karaoke_lrc_parses_prefix_and_suffix_words() {
        let yrc = "[12000,4500](12000,500)Open (12500,400)your (12900,800)eyes";
        assert!(looks_like_karaoke(yrc));
        let parsed = parse_karaoke(yrc);
        let line = parsed.iter().find(|l| !l.text.is_empty()).unwrap();
        assert_eq!(parsed.iter().filter(|l| !l.text.is_empty()).count(), 1);
        assert_eq!(line.time_ms, 12000);
        assert_eq!(line.text, "Open your eyes");
        assert_eq!(line.words.len(), 3);
        assert_eq!(
            line.words[0],
            LyricsWord {
                start_ms: 12000,
                end_ms: 12500,
                text: "Open".into()
            }
        );
        assert_eq!(line.sung_until_ms, Some(16500));

        let raw = "LyricContent=\"[0,3000]Open(0,500) your(500,700) eyes(1200,600)\"";
        assert!(looks_like_karaoke(raw));
        let lines = parse_karaoke(raw);
        assert_eq!(lines[0].text, "Open your eyes");
        assert_eq!(lines[0].words.len(), 3);
    }

    #[test]
    fn provider_payload_auto_unwrapping() {
        let json_envelope = r#"{"status":"success","data":{"lyrics":"[00:04.00]First line\n[00:08.00]Second line"}}"#;
        let parsed = parse_provider_lyrics(json_envelope).unwrap();
        assert!(parsed.iter().any(|l| l.text == "First line"));
        assert!(parsed.iter().any(|l| l.text == "Second line"));
        assert_eq!(
            parsed
                .iter()
                .find(|l| l.text == "First line")
                .unwrap()
                .time_ms,
            4000
        );

        let fenced = "```json\n{\"data\":{\"content\":\"[00:01.00]Hello\"}}\n```";
        let lines = parse_provider_lyrics(fenced).unwrap();
        assert_eq!(lines[0].text, "Hello");
        assert_eq!(
            unwrap_provider_payload(r#"{"data":"{\"lyrics\":\"[00:02.00]Nested\"}"}"#).as_deref(),
            Some("[00:02.00]Nested")
        );
    }

    #[test]
    fn provider_payload_rejects_error_envelopes_and_html() {
        assert_eq!(
            unwrap_provider_payload(r#"{"isError":true,"error":"boom"}"#),
            None
        );
        assert!(parse_provider_lyrics(r#"{"ok":false,"error":"nope"}"#).is_none());
        assert!(parse_provider_lyrics("<html><body>not lyrics</body></html>").is_none());
    }

    #[test]
    fn provider_payload_parses_wrapped_ttml_and_plain_lyrics() {
        let wrapped = r#"{"data":{"ttml":"<tt><body><div><p begin=\"00:01.000\" end=\"00:02.000\">Hi</p></div></body></tt>"}}"#;
        assert_eq!(parse_provider_lyrics(wrapped).unwrap()[0].text, "Hi");
        let plain = parse_provider_lyrics("Just a plain line\nAnother plain line").unwrap();
        assert_eq!(
            plain.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            vec!["Just a plain line", "Another plain line"]
        );
        assert_eq!(plain[0].time_ms, 0);
    }

    #[test]
    fn lrc_parses_timestamps_multi_stamps_and_inline_word_stamps() {
        let lines = parse_lrc(
            "[00:10.00][00:40.00]Chorus line\n[00:20.500]Verse <00:20.600>with <00:21.000>words",
        );
        assert_eq!(
            lines.iter().map(|l| l.time_ms).collect::<Vec<_>>(),
            vec![0, 10000, 20500, 40000]
        );
        assert_eq!(lines[1].text, "Chorus line");
        assert_eq!(lines[2].words.len(), 2);
        assert_eq!(lines[2].text, "Verse with words");
    }

    #[test]
    fn lrc_adds_leading_gap_when_first_line_starts_late() {
        let lines = parse_lrc("[00:10.00]Line one\n[00:20.00]Line two");
        assert_eq!(lines[0], LyricsLine::new(0, ""));
        assert_eq!(lines[1].text, "Line one");
    }

    #[test]
    fn lrc_drops_short_gaps_and_keeps_long_instrumental_gaps() {
        let lines = parse_lrc("[00:01.00]A\n[00:03.00]\n[00:05.00]B\n[00:20.00]\n[00:25.00]C");
        let rendered: Vec<String> = lines
            .iter()
            .map(|l| format!("{}:{}", l.time_ms, l.text))
            .collect();
        assert_eq!(rendered, vec!["1000:A", "5000:B", "20000:", "25000:C"]);
    }

    #[test]
    fn lrc_strips_alignment_marker() {
        let lines = parse_lrc("[00:01.00]<R>Right aligned");
        assert_eq!(lines[0].text, "Right aligned");
    }

    #[test]
    fn decodes_html_entities() {
        assert_eq!(
            decode_entities("It&#39;s &amp; &quot;fine&quot; &#x27;ok&#x27;"),
            "It's & \"fine\" 'ok'"
        );
        assert_eq!(decode_entities("unchanged"), "unchanged");
    }
}
