use obsidian_core::LyricsLine;
use regex::Regex;
use std::sync::OnceLock;
use std::time::Duration;

pub const TRANSLATE_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
pub const MAX_BATCH_CHARS: usize = 3200;
pub const MAX_PARALLEL_REQUESTS: usize = 2;
const TRANSLATE_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";

fn marker(index: usize) -> String {
    format!("\u{E000}{index:04}\u{E001}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineSlot {
    pub original_index: usize,
    pub text: String,
    pub is_header: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationBatch {
    pub slots: Vec<LineSlot>,
    pub payload: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchAnswer {
    pub translations: Vec<String>,
    pub source_language: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsTranslationOutcome {
    pub lines: Vec<LyricsLine>,
    pub source_language: String,
}

pub fn create_translation_batches(slots: &[LineSlot]) -> Vec<TranslationBatch> {
    let mut batches: Vec<TranslationBatch> = Vec::new();
    let mut current: Vec<LineSlot> = Vec::new();
    let mut length: usize = 0;
    let flush =
        |current: &mut Vec<LineSlot>, length: &mut usize, batches: &mut Vec<TranslationBatch>| {
            if current.is_empty() {
                return;
            }
            let mut payload = String::new();
            for (index, slot) in current.iter().enumerate() {
                if index > 0 {
                    payload.push('\n');
                    payload.push_str(&marker(index));
                    payload.push('\n');
                }
                payload.push_str(&slot.text);
            }
            batches.push(TranslationBatch {
                slots: current.clone(),
                payload,
            });
            current.clear();
            *length = 0;
        };
    for slot in slots {
        let added = slot.text.chars().count() + 10;
        if !current.is_empty() && length + added > MAX_BATCH_CHARS {
            flush(&mut current, &mut length, &mut batches);
        }
        current.push(slot.clone());
        length += added;
    }
    flush(&mut current, &mut length, &mut batches);
    batches
}

pub async fn request_translation_batch(
    client: &reqwest::Client,
    batch: &TranslationBatch,
    target: &str,
) -> Option<BatchAnswer> {
    request_translation_batch_at(client, TRANSLATE_ENDPOINT, batch, target).await
}

pub async fn request_translation_batch_at(
    client: &reqwest::Client,
    endpoint: &str,
    batch: &TranslationBatch,
    target: &str,
) -> Option<BatchAnswer> {
    let res = client
        .post(endpoint)
        .header("User-Agent", TRANSLATE_UA)
        .header("Accept", "application/json")
        .header(
            "Content-Type",
            "application/x-www-form-urlencoded;charset=UTF-8",
        )
        .form(&[
            ("client", "dict-chrome-ex"),
            ("sl", "auto"),
            ("tl", target),
            ("dt", "t"),
            ("q", batch.payload.as_str()),
        ])
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let raw: serde_json::Value = res.json().await.ok()?;
    let sentences = raw.get(0)?.as_array()?;
    let source_language = raw
        .get(2)
        .and_then(|v| v.as_str())
        .unwrap_or("auto")
        .to_string();
    let mut full = String::new();
    for sentence in sentences {
        if let Some(seg) = sentence.get(0).and_then(|v| v.as_str()) {
            full.push_str(seg);
        }
    }
    static MARKER_RE: OnceLock<Regex> = OnceLock::new();
    let marker_re = MARKER_RE.get_or_init(|| Regex::new("\u{E000}\\d{4}\u{E001}").unwrap());
    let pieces: Vec<String> = marker_re
        .split(&full)
        .map(|p| p.trim().to_string())
        .collect();
    let translations: Vec<String> = batch
        .slots
        .iter()
        .enumerate()
        .map(|(idx, slot)| match pieces.get(idx) {
            Some(piece) if !piece.is_empty() => piece.clone(),
            _ => slot.text.clone(),
        })
        .collect();
    Some(BatchAnswer {
        translations,
        source_language,
    })
}

/// Translates lyric lines, attaching `translated_text` to each line while preserving the original
/// text and timing. Returns `None` when translation is unavailable.
pub async fn translate_lyrics(
    client: &reqwest::Client,
    lines: &[LyricsLine],
    target_language: &str,
) -> Option<LyricsTranslationOutcome> {
    translate_lyrics_at(client, TRANSLATE_ENDPOINT, lines, target_language).await
}

pub async fn translate_lyrics_at(
    client: &reqwest::Client,
    endpoint: &str,
    lines: &[LyricsLine],
    target_language: &str,
) -> Option<LyricsTranslationOutcome> {
    if lines.is_empty() || target_language.trim().is_empty() {
        return None;
    }
    let target = target_language.trim().to_lowercase();
    let mut slots: Vec<LineSlot> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let txt = line.text.trim();
        if txt.is_empty() {
            continue;
        }
        let is_header = txt.starts_with('[') && txt.ends_with(']');
        let clean_text = if is_header {
            txt[1..txt.len() - 1].trim().to_string()
        } else {
            txt.to_string()
        };
        slots.push(LineSlot {
            original_index: index,
            text: clean_text,
            is_header,
        });
    }
    if slots.is_empty() {
        return None;
    }
    let batches = create_translation_batches(&slots);
    let mut answers: Vec<Option<BatchAnswer>> = Vec::new();
    for chunk in batches.chunks(MAX_PARALLEL_REQUESTS) {
        if chunk.len() == 2 {
            let (a, b) = tokio::join!(
                request_translation_batch_at(client, endpoint, &chunk[0], &target),
                request_translation_batch_at(client, endpoint, &chunk[1], &target)
            );
            answers.push(a);
            answers.push(b);
        } else {
            answers.push(request_translation_batch_at(client, endpoint, &chunk[0], &target).await);
        }
    }
    if answers.iter().any(|a| a.is_none()) {
        return None;
    }
    let completed: Vec<BatchAnswer> = answers.into_iter().flatten().collect();
    let source_language = completed
        .first()
        .map(|a| a.source_language.clone())
        .unwrap_or_else(|| "auto".to_string());
    if source_language.eq_ignore_ascii_case(&target) {
        return Some(LyricsTranslationOutcome {
            lines: lines.to_vec(),
            source_language,
        });
    }
    let all_translations: Vec<String> =
        completed.into_iter().flat_map(|a| a.translations).collect();
    let translated_lines: Vec<LyricsLine> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let mut copy = line.clone();
            let slot_index = slots.iter().position(|s| s.original_index == index);
            match slot_index {
                None => {
                    copy.translated_text = None;
                }
                Some(slot_index) => {
                    let raw = all_translations
                        .get(slot_index)
                        .map(|s| s.trim())
                        .unwrap_or("");
                    if raw.is_empty() {
                        copy.translated_text = None;
                    } else if slots[slot_index].is_header {
                        copy.translated_text = Some(format!("[{raw}]"));
                    } else {
                        copy.translated_text = Some(raw.to_string());
                    }
                }
            }
            copy
        })
        .collect();
    Some(LyricsTranslationOutcome {
        lines: translated_lines,
        source_language,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn batches_split_under_3200_chars_with_markers() {
        let slots: Vec<LineSlot> = (0..10)
            .map(|i| LineSlot {
                original_index: i,
                text: "x".repeat(400),
                is_header: false,
            })
            .collect();
        let batches = create_translation_batches(&slots);
        assert!(batches.len() > 1);
        for b in &batches {
            assert!(b.payload.chars().count() <= 3200);
        }
        assert!(batches[0].payload.contains("\u{E000}0001\u{E001}"));
    }

    #[tokio::test]
    async fn translates_lines_through_mock_http_server() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 16384];
            let n = socket.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let body_part = req.split("\r\n\r\n").nth(1).unwrap_or("");
            let params: Vec<(String, String)> = url::form_urlencoded::parse(body_part.as_bytes())
                .into_owned()
                .collect();
            assert!(params
                .iter()
                .any(|(k, v)| k == "client" && v == "dict-chrome-ex"));
            assert!(params.iter().any(|(k, v)| k == "tl" && v == "hi"));
            let q = params
                .iter()
                .find(|(k, _)| k == "q")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            let lines = q.split("\n\u{E000}0001\u{E001}\n").collect::<Vec<_>>();
            let translated = lines
                .iter()
                .map(|l| format!("T:{l}"))
                .collect::<Vec<_>>()
                .join("\n\u{E000}0001\u{E001}\n");
            let json =
                serde_json::json!([[[translated, q, null, null, 1]], null, "en"]).to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                json.len(),
                json
            );
            let _ = socket.write_all(response.as_bytes()).await;
        });
        let client = reqwest::Client::new();
        let endpoint = format!("http://{addr}/translate");
        let lines = vec![
            LyricsLine::new(0, "First line"),
            LyricsLine::new(1000, "Second line"),
            LyricsLine::new(2000, ""),
        ];
        let outcome = translate_lyrics_at(&client, &endpoint, &lines, "hi")
            .await
            .unwrap();
        assert_eq!(outcome.source_language, "en");
        assert_eq!(
            outcome.lines[0].translated_text.as_deref(),
            Some("T:First line")
        );
        assert_eq!(
            outcome.lines[1].translated_text.as_deref(),
            Some("T:Second line")
        );
        assert_eq!(outcome.lines[2].translated_text, None);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn returns_none_when_http_call_fails() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let _ = socket.read(&mut buf).await.unwrap();
            let response = "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope";
            let _ = socket.write_all(response.as_bytes()).await;
        });
        let client = reqwest::Client::new();
        let endpoint = format!("http://{addr}/translate");
        let res =
            translate_lyrics_at(&client, &endpoint, &[LyricsLine::new(0, "Hello")], "hi").await;
        assert!(res.is_none());
        server.await.unwrap();
    }

    #[tokio::test]
    async fn translate_returns_none_for_empty_inputs() {
        let client = reqwest::Client::new();
        assert!(translate_lyrics(&client, &[], "hi").await.is_none());
        assert!(
            translate_lyrics(&client, &[LyricsLine::new(0, "Hello")], "  ")
                .await
                .is_none()
        );
    }
}
