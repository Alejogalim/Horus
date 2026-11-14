//! Have I Been Pwned, with k-anonymity.
//!
//! Only the first five characters of the SHA-1 hash leave the machine. The
//! secret and the full hash stay in Rust. The HTTP call sits behind
//! [`BreachClient`] so tests use a fake and never touch the network.

use std::time::Duration;

use sha1::{Digest, Sha1};

use super::secret::Secret;

/// One answer from Have I Been Pwned for one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreachResult {
    /// How many breach records contain this password; zero means none known.
    pub count: u32,
    /// When the check ran, Unix milliseconds.
    pub checked_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreachError {
    /// The service could not be reached, or answered something unreadable.
    Unavailable,
}

/// The one request a k-anonymity check makes: the suffix list for a five
/// character prefix. Implementations must not send anything else.
pub trait BreachClient {
    fn range(&self, prefix: &str) -> Result<Vec<(String, u32)>, BreachError>;
}

/// Ask the client about `secret`, comparing the suffix locally.
pub fn check_secret(
    client: &dyn BreachClient,
    secret: &Secret,
    now: i64,
) -> Result<BreachResult, BreachError> {
    let hash = Sha1::digest(secret.expose().as_bytes());
    let hex: String = hash.iter().map(|byte| format!("{byte:02X}")).collect();
    let (prefix, suffix) = hex.split_at(5);
    let ranges = client.range(prefix)?;
    let count = ranges
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(suffix))
        .map(|(_, count)| *count)
        .unwrap_or(0);
    Ok(BreachResult {
        count,
        checked_at: now,
    })
}

/// The real client, over HTTPS with rustls.
pub struct UreqBreachClient {
    agent: ureq::Agent,
}

impl UreqBreachClient {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl Default for UreqBreachClient {
    fn default() -> Self {
        Self::new()
    }
}

impl BreachClient for UreqBreachClient {
    fn range(&self, prefix: &str) -> Result<Vec<(String, u32)>, BreachError> {
        // The service only ever sees five hex characters.
        let url = format!("https://api.pwnedpasswords.com/range/{prefix}");
        let body = self
            .agent
            .get(&url)
            .header("User-Agent", "Horus")
            // Pad the answer to a constant-ish size, so the response length
            // says nothing about how common the prefix is.
            .header("Add-Padding", "true")
            .call()
            .map_err(|_| BreachError::Unavailable)?
            .body_mut()
            .read_to_string()
            .map_err(|_| BreachError::Unavailable)?;
        let mut ranges = Vec::new();
        for line in body.lines() {
            let Some((suffix, count)) = line.split_once(':') else {
                continue;
            };
            let Ok(count) = count.trim().parse::<u32>() else {
                continue;
            };
            let suffix = suffix.trim();
            if suffix.len() == 35 && !suffix.is_empty() {
                ranges.push((suffix.to_owned(), count));
            }
        }
        Ok(ranges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Records every prefix asked for and answers with a fixed list.
    struct Fake {
        answer: Vec<(String, u32)>,
        asked: RefCell<Vec<String>>,
        fail: bool,
    }

    impl Fake {
        fn new(answer: Vec<(String, u32)>) -> Self {
            Self {
                answer,
                asked: RefCell::new(Vec::new()),
                fail: false,
            }
        }
    }

    impl BreachClient for Fake {
        fn range(&self, prefix: &str) -> Result<Vec<(String, u32)>, BreachError> {
            self.asked.borrow_mut().push(prefix.to_owned());
            if self.fail {
                return Err(BreachError::Unavailable);
            }
            Ok(self.answer.clone())
        }
    }

    #[test]
    fn only_a_five_character_sha1_prefix_is_sent() {
        // sha1("password") = 5BAA61E4C9B93F3F0682250B6CF8331B7EE68FD8
        const SUFFIX: &str = "1E4C9B93F3F0682250B6CF8331B7EE68FD8";
        let fake = Fake::new(vec![(SUFFIX.to_owned(), 95_217)]);
        let result = check_secret(&fake, &Secret::new("password"), 7).unwrap();
        assert_eq!(result.count, 95_217);
        assert_eq!(result.checked_at, 7);

        let asked = fake.asked.borrow();
        assert_eq!(*asked, ["5BAA6"]);
        assert_eq!(asked[0].chars().count(), 5);
        assert!(asked[0].chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!asked[0].contains("password"));
        assert!(!asked[0].contains(SUFFIX), "the full hash stays here");
    }

    #[test]
    fn a_secret_with_no_match_is_not_leaked() {
        let fake = Fake::new(vec![("0000000000000000000000000000000000A".to_owned(), 4)]);
        let result = check_secret(&fake, &Secret::new("a unique passphrase"), 1).unwrap();
        assert_eq!(result.count, 0);
        assert_eq!(fake.asked.borrow().len(), 1);
    }

    #[test]
    fn a_failed_request_is_an_error_not_a_zero() {
        let mut fake = Fake::new(Vec::new());
        fake.fail = true;
        assert_eq!(
            check_secret(&fake, &Secret::new("password"), 1),
            Err(BreachError::Unavailable)
        );
    }
}
