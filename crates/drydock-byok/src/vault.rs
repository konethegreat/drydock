//! OS-native credential vault storage for user-supplied LLM API keys.

use drydock_core::{DrydockError, DrydockResult};
use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

/// Service namespace used inside OS credential vaults.
pub const KEYRING_SERVICE: &str = "dev.drydock.byok";

/// Wrapper around a user-supplied API key that never prints the secret in `Debug` or `Display`.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// Creates a new `ApiKey`, rejecting empty or whitespace-only inputs.
    pub fn new(raw: impl Into<String>) -> DrydockResult<Self> {
        let value = raw.into().trim().to_string();
        if value.is_empty() {
            return Err(DrydockError::InvalidInput(
                "API key cannot be empty".to_string(),
            ));
        }
        Ok(Self(value))
    }

    /// Exposes the raw secret strictly for outbound Authorization headers.
    pub fn expose_secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey([REDACTED])")
    }
}

impl fmt::Display for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Abstract secret vault allowing OS-native storage in production and memory storage in tests.
pub trait SecretVault: Send + Sync {
    /// Stores or replaces the API key under `account`.
    fn set_key(&self, account: &str, key: &ApiKey) -> DrydockResult<()>;
    /// Retrieves the API key under `account`, if present.
    fn get_key(&self, account: &str) -> DrydockResult<Option<ApiKey>>;
    /// Removes the stored API key under `account`.
    fn delete_key(&self, account: &str) -> DrydockResult<()>;
}

/// Production vault backed by Windows Credential Manager, macOS Keychain, or Linux Secret Service.
#[derive(Debug, Clone)]
pub struct OsKeyringVault {
    service: String,
}

impl Default for OsKeyringVault {
    fn default() -> Self {
        Self::new(KEYRING_SERVICE)
    }
}

impl OsKeyringVault {
    /// Creates an OS keyring vault scoped to `service`.
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, account: &str) -> DrydockResult<keyring::Entry> {
        keyring::Entry::new(&self.service, account)
            .map_err(|e| DrydockError::Backend(format!("keyring entry init failed: {e}")))
    }
}

impl SecretVault for OsKeyringVault {
    fn set_key(&self, account: &str, key: &ApiKey) -> DrydockResult<()> {
        let entry = self.entry(account)?;
        entry
            .set_password(key.expose_secret())
            .map_err(|e| DrydockError::Backend(format!("keyring write failed: {e}")))
    }

    fn get_key(&self, account: &str) -> DrydockResult<Option<ApiKey>> {
        let entry = self.entry(account)?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(ApiKey::new(secret)?)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(DrydockError::Backend(format!("keyring read failed: {e}"))),
        }
    }

    fn delete_key(&self, account: &str) -> DrydockResult<()> {
        let entry = self.entry(account)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(DrydockError::Backend(format!("keyring delete failed: {e}"))),
        }
    }
}

/// Thread-safe in-memory vault for automated tests and ephemeral sessions.
#[derive(Debug, Default)]
pub struct InMemoryVault {
    secrets: Mutex<HashMap<String, ApiKey>>,
}

impl SecretVault for InMemoryVault {
    fn set_key(&self, account: &str, key: &ApiKey) -> DrydockResult<()> {
        let mut guard = self
            .secrets
            .lock()
            .map_err(|_| DrydockError::Backend("vault lock poisoned".to_string()))?;
        guard.insert(account.to_string(), key.clone());
        Ok(())
    }

    fn get_key(&self, account: &str) -> DrydockResult<Option<ApiKey>> {
        let guard = self
            .secrets
            .lock()
            .map_err(|_| DrydockError::Backend("vault lock poisoned".to_string()))?;
        Ok(guard.get(account).cloned())
    }

    fn delete_key(&self, account: &str) -> DrydockResult<()> {
        let mut guard = self
            .secrets
            .lock()
            .map_err(|_| DrydockError::Backend("vault lock poisoned".to_string()))?;
        guard.remove(account);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_redacts_secret_in_debug_and_display() {
        let key = ApiKey::new("sk-top-secret-value-123").unwrap();
        assert!(!format!("{key:?}").contains("top-secret"));
        assert!(!format!("{key}").contains("top-secret"));
        assert_eq!(format!("{key}"), "[REDACTED]");
        assert_eq!(key.expose_secret(), "sk-top-secret-value-123");
    }

    #[test]
    fn rejects_empty_api_key() {
        assert!(ApiKey::new("   ").is_err());
    }

    #[test]
    fn in_memory_vault_supports_crud_lifecycle() {
        let vault = InMemoryVault::default();
        assert!(vault.get_key("openai").unwrap().is_none());
        let key = ApiKey::new("test-key-value").unwrap();
        vault.set_key("openai", &key).unwrap();
        assert_eq!(
            vault.get_key("openai").unwrap().unwrap().expose_secret(),
            "test-key-value"
        );
        vault.delete_key("openai").unwrap();
        assert!(vault.get_key("openai").unwrap().is_none());
    }
}
