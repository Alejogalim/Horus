//! A secret that cannot be printed, displayed or serialised by accident.

use zeroize::Zeroizing;

/// A key's secret: a password, an API key, or the body of a secure note.
///
/// The inner string is zeroed when the value is dropped. `Debug` prints
/// `Secret(***)` and there is deliberately no `Display`, `Serialize` or
/// `Clone`: the only way out is [`Secret::expose`], which callers use at the
/// few moments a secret is genuinely needed (reveal, copy, a breach check).
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(Zeroizing::new(text.into()))
    }

    /// The secret itself. Never pass this to a log, an error message or the
    /// search index.
    pub fn expose(&self) -> &str {
        self.0.as_str()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn char_count(&self) -> usize {
        self.0.chars().count()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_secret() {
        let secret = Secret::new("correct horse battery staple");
        assert_eq!(format!("{secret:?}"), "Secret(***)");
        assert!(!format!("{secret:?}").contains("horse"));
    }
}
