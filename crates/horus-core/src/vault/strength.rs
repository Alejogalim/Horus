//! Passphrase strength: advice from `zxcvbn`, never a rule.
//!
//! The passphrase is only borrowed for the estimate. Nothing here logs it,
//! stores it or returns it: the result has four levels, a short label and one
//! line of advice.

use serde::Serialize;
use zeroize::Zeroizing;

/// Four levels, from "very weak" to "strong". The existing minimum length is
/// the only hard rule; a level is advice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PassphraseStrength {
    /// 1 (very weak) to 4 (strong).
    pub level: u8,
    /// A calm, short label for the level.
    pub label: String,
    /// One line of advice, never the passphrase itself.
    pub hint: String,
    /// `zxcvbn`'s own warning, when it has one.
    pub warning: Option<String>,
    /// `zxcvbn`'s suggestions, for a caller that wants more than one line.
    pub suggestions: Vec<String>,
}

/// Estimate a passphrase's strength. The input is wrapped in [`Zeroizing`] by
/// the caller and never leaves this function.
pub fn passphrase_strength(passphrase: &str) -> PassphraseStrength {
    let input = Zeroizing::new(passphrase.to_owned());
    let entropy = zxcvbn::zxcvbn(input.as_str(), &[]);
    let level = level_of(entropy.score());
    let feedback = entropy.feedback();
    let warning = feedback
        .and_then(|feedback| feedback.warning())
        .map(|warning| warning.to_string());
    let suggestions: Vec<String> = feedback
        .map(|feedback| {
            feedback
                .suggestions()
                .iter()
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let hint = match (&warning, suggestions.first()) {
        (Some(warning), _) => warning.clone(),
        (None, Some(suggestion)) => suggestion.clone(),
        (None, None) => level_hint(level).to_owned(),
    };
    PassphraseStrength {
        level,
        label: level_label(level).to_owned(),
        hint,
        warning,
        suggestions,
    }
}

fn level_of(score: zxcvbn::Score) -> u8 {
    match score {
        zxcvbn::Score::Zero => 1,
        zxcvbn::Score::One => 2,
        zxcvbn::Score::Two => 3,
        zxcvbn::Score::Three | zxcvbn::Score::Four => 4,
        // `Score` is non-exhaustive; a future level is treated as the middle.
        _ => 2,
    }
}

fn level_label(level: u8) -> &'static str {
    match level {
        1 => "Very weak",
        2 => "Weak",
        3 => "Good",
        _ => "Strong",
    }
}

fn level_hint(level: u8) -> &'static str {
    match level {
        1 | 2 => "Add a few more words",
        3 => "A few more words would make it stronger",
        _ => "That is a strong passphrase",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_rise_with_the_estimate() {
        // A common word is the weakest level.
        let weak = passphrase_strength("password");
        assert_eq!(weak.level, 1, "{weak:?}");
        // A short, obvious string stays near the bottom.
        assert!(passphrase_strength("abc123").level <= 2);
        // Four unrelated words are strong.
        let strong = passphrase_strength("correct horse battery staple");
        assert!(strong.level >= 3, "{strong:?}");
        assert!(strong.level > weak.level, "{strong:?}");
        assert_eq!(strong.label, level_label(strong.level));
        // Every level and its hint agree, and the level never falls as the
        // estimate improves.
        let mut previous = 0;
        for pass in [
            "password",
            "abc123",
            "horus vault notes",
            "correct horse battery staple",
        ] {
            let strength = passphrase_strength(pass);
            assert!(strength.level >= previous, "{pass}: {strength:?}");
            assert!(!strength.hint.is_empty());
            assert!(!strength.label.is_empty());
            previous = strength.level;
        }
    }

    #[test]
    fn the_result_never_contains_the_passphrase() {
        let passphrase = "PlaintextPassphraseMarker-4f9d";
        let strength = passphrase_strength(passphrase);
        let json = serde_json::to_string(&strength).unwrap();
        assert!(!json.contains(passphrase), "{json}");
        assert!(!strength.hint.contains(passphrase));
    }

    #[test]
    fn every_level_has_a_label_and_a_hint() {
        for level in 1..=4 {
            assert!(!level_label(level).is_empty());
            assert!(!level_hint(level).is_empty());
        }
    }
}
