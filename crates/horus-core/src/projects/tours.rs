//! Guided tours as data.
//!
//! A tour is a title and an ordered list of steps: a path relative to the
//! project folder and the sentence shown while the Map is centred on it. Tours
//! live in `projects.db`, so agents can write them while the vault is locked.
//!
//! The parser is the Rust port of `apps/desktop/src/features/projects/tour.ts`:
//! one stop per non-empty line of `path: sentence`, with a leading list marker
//! allowed. The two implementations are kept in step by
//! `fixtures/tours/parse_cases.json`.

use serde::{Deserialize, Serialize};

use crate::Result;

/// Longest title a tour may carry.
pub const MAX_TOUR_TITLE_CHARS: usize = 200;
/// Longest sentence one step may carry.
pub const MAX_STEP_CHARS: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TourStop {
    /// Relative to the project folder, `/` separated.
    pub path: String,
    /// The sentence shown while the graph is centred on `path`.
    #[serde(rename = "note", alias = "text")]
    pub text: String,
}

/// Whether a Life page's title marks it as a tour (the old way of writing one).
pub fn is_tour_title(title: &str) -> bool {
    title.trim().to_lowercase().starts_with("tour")
}

/// A path typed in a tour: no leading `/` or `./`, `/` separated.
pub fn normalize_rel_path(raw: &str) -> String {
    let mut path = raw.trim().replace('\\', "/");
    while let Some(rest) = path.strip_prefix("./") {
        path = rest.to_owned();
    }
    path.trim_start_matches('/').to_owned()
}

/// One stop per non-empty line of `path: sentence`. A line without a colon, or
/// with an empty path or sentence, is not a stop.
pub fn parse_tour(text: &str) -> Vec<TourStop> {
    let mut stops = Vec::new();
    for raw in text.split('\n') {
        let mut line = raw.trim();
        // A list marker, as the Markdown writer and a person would add it.
        line = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .or_else(|| line.strip_prefix("• "))
            .unwrap_or(line);
        if let Some(rest) = numbered_marker(line) {
            line = rest;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(colon) = line.find(':') else {
            continue;
        };
        if colon == 0 {
            continue;
        }
        let path = normalize_rel_path(&line[..colon]);
        let sentence = line[colon + 1..].trim();
        if path.is_empty() || sentence.is_empty() {
            continue;
        }
        stops.push(TourStop {
            path,
            text: sentence.to_owned(),
        });
    }
    stops
}

/// `1. ` or `1) ` at the start of a line.
fn numbered_marker(line: &str) -> Option<&str> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let rest = &line[digits..];
    let rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?;
    rest.strip_prefix(' ')
}

/// Check and trim a tour before it is stored.
pub fn clean_tour(title: &str, mut steps: Vec<TourStop>) -> Result<(String, Vec<TourStop>)> {
    let title = title.trim();
    if title.is_empty() {
        return Err(crate::Error::InvalidInput("a tour needs a title".into()));
    }
    let title: String = title.chars().take(MAX_TOUR_TITLE_CHARS).collect();
    steps.retain(|step| {
        let path = normalize_rel_path(&step.path);
        !path.is_empty() && !step.text.trim().is_empty()
    });
    if steps.is_empty() {
        return Err(crate::Error::InvalidInput(
            "a tour needs at least one step".into(),
        ));
    }
    for step in &mut steps {
        step.path = normalize_rel_path(&step.path);
        // The path must stay inside the project. The caller also checks that it
        // names something real when the folder is on this device.
        let _ = super::ProjectStore::validate_rel_path(&step.path)?;
        if step.text.chars().count() > MAX_STEP_CHARS {
            return Err(crate::Error::InvalidInput(format!(
                "a tour step is longer than {MAX_STEP_CHARS} characters"
            )));
        }
    }
    Ok((title, steps))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paths_and_sentences_like_the_app_does() {
        let text = "\
Tour of the core
- src/main.rs: Start at the program's entry point.
1. src/door/service.rs: The permission pipeline lives here.
* ./docs/API.md: What other apps may call.
no colon here
: empty path
src/empty.rs:
";
        assert_eq!(
            parse_tour(text),
            [
                TourStop {
                    path: "src/main.rs".into(),
                    text: "Start at the program's entry point.".into()
                },
                TourStop {
                    path: "src/door/service.rs".into(),
                    text: "The permission pipeline lives here.".into()
                },
                TourStop {
                    path: "docs/API.md".into(),
                    text: "What other apps may call.".into()
                },
            ]
        );
    }

    #[test]
    fn tour_titles_are_recognised_and_steps_are_checked() {
        assert!(is_tour_title("Tour: the door"));
        assert!(is_tour_title("  TOUR "));
        assert!(!is_tour_title("Detour"));

        let (title, steps) = clean_tour(
            "  Walk  ",
            vec![TourStop {
                path: "/src/main.rs".into(),
                text: "Here".into(),
            }],
        )
        .unwrap();
        assert_eq!(title, "Walk");
        assert_eq!(steps[0].path, "src/main.rs");
        assert_eq!(steps[0].text, "Here");

        assert!(clean_tour(" ", vec![]).is_err());
        assert!(clean_tour("Walk", vec![]).is_err());
        assert!(clean_tour(
            "Walk",
            vec![TourStop {
                path: "../escape".into(),
                text: "x".into()
            }]
        )
        .is_err());
    }
}
