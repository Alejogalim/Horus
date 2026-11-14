//! Password and passphrase generation, using the operating system's randomness.

use rand::seq::SliceRandom;
use rand::RngExt;

use super::words::WORDS;
use crate::{Error, Result};

pub const MIN_PASSWORD_LENGTH: usize = 8;
pub const MAX_PASSWORD_LENGTH: usize = 128;
pub const MIN_WORDS: usize = 3;
pub const MAX_WORDS: usize = 12;
const MAX_SEPARATOR_CHARS: usize = 3;

/// Characters that are easy to confuse in a password someone has to retype.
const AMBIGUOUS: [char; 5] = ['0', 'O', '1', 'l', 'I'];

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{};:,.?/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasswordOptions {
    pub length: usize,
    pub symbols: bool,
    pub digits: bool,
    pub exclude_ambiguous: bool,
}

impl Default for PasswordOptions {
    fn default() -> Self {
        Self {
            length: 20,
            symbols: true,
            digits: true,
            exclude_ambiguous: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassphraseOptions {
    pub words: usize,
    pub separator: String,
}

impl Default for PassphraseOptions {
    fn default() -> Self {
        Self {
            words: 5,
            separator: "-".to_owned(),
        }
    }
}

fn alphabet(characters: &str, exclude_ambiguous: bool) -> Vec<char> {
    characters
        .chars()
        .filter(|c| !exclude_ambiguous || !AMBIGUOUS.contains(c))
        .collect()
}

fn pick(pool: &[char]) -> char {
    let mut rng = rand::rng();
    pool[rng.random_range(0..pool.len())]
}

/// A random password with at least one character from every selected class.
///
/// Lowercase and uppercase letters are always present; digits and symbols
/// follow the options. The result is shuffled so the guaranteed characters do
/// not sit in a predictable place.
pub fn generate_password(options: &PasswordOptions) -> Result<String> {
    if !(MIN_PASSWORD_LENGTH..=MAX_PASSWORD_LENGTH).contains(&options.length) {
        return Err(Error::InvalidInput(format!(
            "a password must be {MIN_PASSWORD_LENGTH} to {MAX_PASSWORD_LENGTH} characters long"
        )));
    }
    let mut classes = vec![
        alphabet(LOWER, options.exclude_ambiguous),
        alphabet(UPPER, options.exclude_ambiguous),
    ];
    if options.digits {
        classes.push(alphabet(DIGITS, options.exclude_ambiguous));
    }
    if options.symbols {
        classes.push(alphabet(SYMBOLS, options.exclude_ambiguous));
    }
    if options.length < classes.len() {
        return Err(Error::InvalidInput(
            "the password is too short for the selected character classes".into(),
        ));
    }

    let mut characters = Vec::with_capacity(options.length);
    for class in &classes {
        characters.push(pick(class));
    }
    let pool: Vec<char> = classes.iter().flatten().copied().collect();
    while characters.len() < options.length {
        characters.push(pick(&pool));
    }
    characters.shuffle(&mut rand::rng());
    Ok(characters.into_iter().collect())
}

/// A passphrase of `words` words from the bundled list, joined by `separator`.
pub fn generate_passphrase(options: &PassphraseOptions) -> Result<String> {
    if !(MIN_WORDS..=MAX_WORDS).contains(&options.words) {
        return Err(Error::InvalidInput(format!(
            "a passphrase must be {MIN_WORDS} to {MAX_WORDS} words"
        )));
    }
    if options.separator.chars().count() > MAX_SEPARATOR_CHARS
        || options.separator.chars().any(char::is_control)
    {
        return Err(Error::InvalidInput(
            "the separator must be at most three characters".into(),
        ));
    }
    let mut rng = rand::rng();
    let mut out = String::new();
    let mut previous: Option<&str> = None;
    for index in 0..options.words {
        if index > 0 {
            out.push_str(&options.separator);
        }
        // Avoid the same word twice in a row, which looks like a mistake.
        let word = loop {
            let candidate = WORDS[rng.random_range(0..WORDS.len())];
            if Some(candidate) != previous || WORDS.len() == 1 {
                break candidate;
            }
        };
        out.push_str(word);
        previous = Some(word);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_the_right_length_and_has_every_selected_class() {
        for _ in 0..200 {
            let options = PasswordOptions::default();
            let password = generate_password(&options).unwrap();
            assert_eq!(password.chars().count(), options.length);
            assert!(password.chars().any(|c| c.is_ascii_lowercase()));
            assert!(password.chars().any(|c| c.is_ascii_uppercase()));
            assert!(password.chars().any(|c| c.is_ascii_digit()));
            assert!(password.chars().any(|c| SYMBOLS.contains(c)));
            assert!(
                !password.chars().any(|c| AMBIGUOUS.contains(&c)),
                "ambiguous characters are excluded: {password}"
            );
        }

        // Without digits or symbols, neither appears but the classes that are
        // selected still each appear.
        for _ in 0..50 {
            let options = PasswordOptions {
                length: 8,
                symbols: false,
                digits: false,
                exclude_ambiguous: false,
            };
            let password = generate_password(&options).unwrap();
            assert_eq!(password.chars().count(), 8);
            assert!(password.chars().any(|c| c.is_ascii_lowercase()));
            assert!(password.chars().any(|c| c.is_ascii_uppercase()));
            assert!(!password.chars().any(|c| c.is_ascii_digit()));
            assert!(!password.chars().any(|c| SYMBOLS.contains(c)));
        }
    }

    #[test]
    fn every_character_comes_from_the_allowed_alphabet() {
        let options = PasswordOptions {
            length: 64,
            symbols: true,
            digits: true,
            exclude_ambiguous: false,
        };
        let allowed: String = [LOWER, UPPER, DIGITS, SYMBOLS].concat();
        let password = generate_password(&options).unwrap();
        assert!(password.chars().all(|c| allowed.contains(c)));
    }

    #[test]
    fn a_passphrase_uses_the_list_and_the_separator() {
        let options = PassphraseOptions {
            words: 6,
            separator: ".".to_owned(),
        };
        let passphrase = generate_passphrase(&options).unwrap();
        let parts: Vec<&str> = passphrase.split('.').collect();
        assert_eq!(parts.len(), 6);
        assert!(parts.iter().all(|word| WORDS.contains(word)));
        assert!(passphrase.chars().count() >= 6 * 3 + 5);
    }

    #[test]
    fn the_options_are_checked() {
        assert!(matches!(
            generate_password(&PasswordOptions {
                length: 4,
                ..PasswordOptions::default()
            }),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            generate_passphrase(&PassphraseOptions {
                words: 2,
                separator: "-".to_owned()
            }),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            generate_passphrase(&PassphraseOptions {
                words: 5,
                separator: "----".to_owned()
            }),
            Err(Error::InvalidInput(_))
        ));
        // Zero characters between words is a choice, not an error.
        assert!(generate_passphrase(&PassphraseOptions {
            words: 4,
            separator: String::new()
        })
        .is_ok());
    }
}
