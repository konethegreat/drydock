//! Deterministic local username and sensitive folder redaction before outbound LLM calls.

/// Replaces local usernames and configured path fragments with reversible tokens.
#[derive(Debug, Clone, Default)]
pub struct PathRedactor {
    mappings: Vec<(String, String)>,
}

impl PathRedactor {
    /// Creates a redactor replacing each `(raw_value, token)` pair deterministically.
    pub fn new(mappings: Vec<(String, String)>) -> Self {
        let mut filtered: Vec<(String, String)> = mappings
            .into_iter()
            .filter(|(raw, tok)| !raw.is_empty() && !tok.is_empty())
            .collect();
        // Replace longer strings first so full home paths beat bare usernames.
        filtered.sort_by_key(|(raw, _)| std::cmp::Reverse(raw.len()));
        Self { mappings: filtered }
    }

    /// Builds a default redactor from the host environment's user profile variables.
    pub fn from_env() -> Self {
        let mut pairs = Vec::new();
        if let Ok(profile) = std::env::var("USERPROFILE") {
            pairs.push((profile.clone(), "<USER_HOME>".to_string()));
            pairs.push((profile.replace('\\', "/"), "<USER_HOME>".to_string()));
        }
        if let Ok(home) = std::env::var("HOME") {
            pairs.push((home, "<USER_HOME>".to_string()));
        }
        for var in ["USERNAME", "USER"] {
            if let Ok(user) = std::env::var(var) {
                if user.len() >= 3 {
                    pairs.push((user, "<USER>".to_string()));
                }
            }
        }
        Self::new(pairs)
    }

    /// Replaces sensitive raw substrings in `text` with opaque tokens.
    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (raw, token) in &self.mappings {
            out = out.replace(raw, token);
        }
        out
    }

    /// Restores opaque tokens back to their original local paths on-device.
    pub fn restore(&self, text: &str) -> String {
        let mut out = text.to_string();
        // Reverse order restores bare username tokens after longer paths.
        for (raw, token) in self.mappings.iter().rev() {
            out = out.replace(token, raw);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_and_restores_user_home_and_username() {
        let redactor = PathRedactor::new(vec![
            (r"C:\Users\Alice".to_string(), "<USER_HOME>".to_string()),
            ("Alice".to_string(), "<USER>".to_string()),
        ]);

        let raw = r"Found 4 GB in C:\Users\Alice\AppData\Local\Temp for Alice";
        let scrubbed = redactor.redact(raw);
        assert!(!scrubbed.contains("Alice"));
        assert!(scrubbed.contains("<USER_HOME>"));
        assert!(scrubbed.contains("<USER>"));
        assert_eq!(redactor.restore(&scrubbed), raw);
    }

    #[test]
    fn empty_redactor_is_a_clean_passthrough() {
        let redactor = PathRedactor::default();
        assert_eq!(redactor.redact("hello"), "hello");
        assert_eq!(redactor.restore("hello"), "hello");
    }
}
