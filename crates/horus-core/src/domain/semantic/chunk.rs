//! Chunk page text for embedding.
//!
//! A page is split at headings and paragraph breaks into pieces of roughly
//! 300–500 tokens, with a small overlap so a thought that straddles a boundary
//! is not lost. There is no tokenizer here: one token is about four characters
//! in English, which is close enough for chunking and keeps this module
//! independent of the model.

/// Roughly how large a chunk should be, in tokens.
pub const TARGET_TOKENS: usize = 400;
/// The hard ceiling for one chunk, in tokens.
pub const MAX_TOKENS: usize = 500;
/// How much of the previous chunk is repeated at the start of the next.
pub const OVERLAP_TOKENS: usize = 60;

const CHARS_PER_TOKEN: usize = 4;
const TARGET_CHARS: usize = TARGET_TOKENS * CHARS_PER_TOKEN;
const MAX_CHARS: usize = MAX_TOKENS * CHARS_PER_TOKEN;
const OVERLAP_CHARS: usize = OVERLAP_TOKENS * CHARS_PER_TOKEN;
/// Do not open a new chunk with less room than this: it would be a fragment.
const MIN_GROW_CHARS: usize = 200;

/// One piece of a page, ready to embed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub text: String,
}

/// The approximate token count of `text`, used for chunking and progress.
pub fn approx_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(CHARS_PER_TOKEN)
}

/// Split a page's Markdown into overlapping chunks. An empty page has none.
pub fn chunk_text(text: &str) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut current = String::new();
    for block in blocks(text) {
        // A heading is a natural boundary: start a fresh chunk there rather
        // than let the previous section's tail run into the new one.
        if block.starts_with('#') {
            if !current.trim().is_empty() {
                flush(&mut current, &mut out);
            }
            current.clear();
        }
        let mut rest = block;
        while !rest.is_empty() {
            let current_len = current.chars().count();
            // A new chunk starts when the current one is full, or too full to
            // take a meaningful piece of the next block.
            if !current.trim().is_empty()
                && TARGET_CHARS.saturating_sub(current_len) < MIN_GROW_CHARS
            {
                flush(&mut current, &mut out);
                continue;
            }
            let room = MAX_CHARS.saturating_sub(current_len + 1);
            let (head, tail) = take_prefix(&rest, room);
            if head.is_empty() {
                flush(&mut current, &mut out);
                continue;
            }
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(&head);
            rest = tail;
            if current.chars().count() >= TARGET_CHARS {
                flush(&mut current, &mut out);
            }
        }
    }
    flush(&mut current, &mut out);
    out
}

/// Paragraphs and headings, in order. A heading always starts its own block so
/// a chunk begins there; blank lines separate paragraphs.
fn blocks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let trimmed = line.trim_end();
        if trimmed.trim_start().starts_with('#') {
            flush_block(&mut out, &mut current);
            if !trimmed.trim().is_empty() {
                out.push(trimmed.trim().to_owned());
            }
        } else if trimmed.trim().is_empty() {
            flush_block(&mut out, &mut current);
        } else {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(trimmed);
        }
    }
    flush_block(&mut out, &mut current);
    out
}

fn flush_block(out: &mut Vec<String>, current: &mut String) {
    let block = current.trim();
    if !block.is_empty() {
        out.push(block.to_owned());
    }
    current.clear();
}

/// Take at most `max_chars` from the start of `text`, cutting at a word when
/// one is close by. Returns the piece and the rest, both trimmed.
fn take_prefix(text: &str, max_chars: usize) -> (String, String) {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return (text.trim().to_owned(), String::new());
    }
    if max_chars == 0 {
        return (String::new(), text.trim().to_owned());
    }
    let mut cut = max_chars;
    let floor = max_chars.saturating_sub(80);
    while cut > floor && !chars[cut].is_whitespace() {
        cut -= 1;
    }
    let head: String = chars[..cut].iter().collect();
    let tail: String = chars[cut..].iter().collect();
    (head.trim_end().to_owned(), tail.trim_start().to_owned())
}

/// Emit the current chunk, then seed the next one with its tail.
fn flush(current: &mut String, out: &mut Vec<Chunk>) {
    let text = current.trim();
    if !text.is_empty() && out.last().is_none_or(|last| last.text != text) {
        out.push(Chunk {
            text: text.to_owned(),
        });
    }
    *current = overlap_tail(text);
}

/// The last [`OVERLAP_CHARS`] characters of `text`, starting at a word.
fn overlap_tail(text: &str) -> String {
    let count = text.chars().count();
    if count <= OVERLAP_CHARS {
        return text.to_owned();
    }
    let tail: String = text.chars().skip(count - OVERLAP_CHARS).collect();
    match tail.find(char::is_whitespace) {
        Some(at) => tail[at..].trim_start().to_owned(),
        None => tail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(size: usize) -> String {
        let sentence = "The colorimeter measures absorbance at a fixed wavelength. ";
        sentence.repeat(size / sentence.len() + 1)
    }

    #[test]
    fn an_empty_page_has_no_chunks() {
        assert!(chunk_text("").is_empty());
        assert!(chunk_text("   \n\n  ").is_empty());
    }

    #[test]
    fn a_short_page_is_one_chunk() {
        let chunks = chunk_text("# Chemistry IA\n\nThe colorimeter measured absorbance.");
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].text.starts_with("# Chemistry IA"));
        assert!(chunks[0].text.contains("colorimeter"));
    }

    #[test]
    fn long_pages_split_at_a_heading_and_stay_within_the_ceiling() {
        let page = format!(
            "# First\n\n{}\n\n# Second\n\n{}\n\n# Third\n\n{}",
            text(3000),
            text(3000),
            text(3000)
        );
        let chunks = chunk_text(&page);
        assert!(chunks.len() >= 3, "{}", chunks.len());
        for chunk in &chunks {
            assert!(
                chunk.text.chars().count() <= MAX_CHARS,
                "chunk of {} chars",
                chunk.text.chars().count()
            );
            assert!(approx_tokens(&chunk.text) <= MAX_TOKENS + 1);
        }
        // A heading starts a later chunk rather than being buried mid-chunk.
        assert!(chunks.iter().any(|c| c.text.starts_with("# Second")));
    }

    #[test]
    fn consecutive_chunks_overlap() {
        let chunks = chunk_text(&text(8000));
        assert!(chunks.len() >= 2);
        for pair in chunks.windows(2) {
            let tail: String = {
                let count = pair[0].text.chars().count();
                pair[0]
                    .text
                    .chars()
                    .skip(count.saturating_sub(40))
                    .collect()
            };
            assert!(
                pair[1].text.contains(&tail),
                "no overlap between {:?} and {:?}",
                &pair[0].text[pair[0].text.len().saturating_sub(60)..],
                &pair[1].text[..pair[1].text.len().min(60)]
            );
        }
    }

    #[test]
    fn a_single_huge_paragraph_is_cut_at_words() {
        let page = "supercalifragilistic ".repeat(1200);
        let chunks = chunk_text(&page);
        assert!(chunks.len() > 1);
        for chunk in &chunks {
            assert!(!chunk.text.starts_with(' '));
            assert!(!chunk.text.ends_with(' '));
        }
    }
}
