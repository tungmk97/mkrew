//! Where secrets live (ADR 0123): the OS keyring in production, a map in tests.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::sync::{Arc, Mutex, PoisonError};

use mkrew_protocol::Secret;
use ulid::Ulid;

use super::DbError;

/// Set to `memory` by the e2e tests, so they never touch the real credential store.
const ENV_SECRETS: &str = "MKREW_SECRETS";
/// The speech provider's API key (ADR 0132).
pub const SONIOX: &str = "soniox";

/// The keyring user of a database password; existing entries depend on it.
pub fn db_account(id: Ulid) -> String {
    format!("db/{id}")
}

/// The keyring user of a GitHub or GitLab token; existing entries depend on it.
pub fn forge_account(id: Ulid) -> String {
    format!("forge/{id}")
}

/// The OS keyring, unless `MKREW_SECRETS=memory`. Secrets in memory are gone when the daemon
/// stops.
pub fn open() -> Arc<dyn SecretStore> {
    if in_memory(std::env::var_os(ENV_SECRETS).as_deref()) {
        tracing::warn!("secrets are kept in memory only ({ENV_SECRETS})");
        return Arc::new(MemoryStore::default());
    }
    Arc::new(KeyringStore)
}

/// The rule for the value of `MKREW_SECRETS`.
fn in_memory(value: Option<&OsStr>) -> bool {
    value.is_some_and(|v| v == "memory")
}

/// Stores one secret per account name. Calls block: run them in `spawn_blocking` when many
/// can pile up (`db.list`).
pub trait SecretStore: Send + Sync {
    /// The store works on this OS. `false` hides the Password choice in the dialog.
    fn available(&self) -> bool;
    fn get(&self, account: &str) -> Result<Option<Secret>, DbError>;
    fn set(&self, account: &str, secret: &Secret) -> Result<(), DbError>;
    /// An absent entry is `Ok`.
    fn delete(&self, account: &str) -> Result<(), DbError>;
}

/// The OS credential store: service `mkrew`, user the account name (Windows Credential Manager,
/// macOS Keychain). Linux has no backend (ponytail: Secret Service pulls in D-Bus; add it when
/// Linux users ask), so `available` is false there and every call but `set` is a no-op.
pub struct KeyringStore;

impl KeyringStore {
    fn entry(account: &str) -> Result<keyring::Entry, DbError> {
        keyring::Entry::new("mkrew", account).map_err(keyring_error)
    }
}

fn keyring_error(e: keyring::Error) -> DbError {
    DbError::Internal(format!("OS keyring: {e}"))
}

impl SecretStore for KeyringStore {
    fn available(&self) -> bool {
        cfg!(any(windows, target_os = "macos"))
    }

    fn get(&self, account: &str) -> Result<Option<Secret>, DbError> {
        if !self.available() {
            return Ok(None);
        }
        match Self::entry(account)?.get_password() {
            Ok(password) => Ok(Some(Secret(password))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(keyring_error(e)),
        }
    }

    fn set(&self, account: &str, secret: &Secret) -> Result<(), DbError> {
        if !self.available() {
            return Err(DbError::Internal(
                "The OS keyring is not available on this system.".into(),
            ));
        }
        Self::entry(account)?
            .set_password(&secret.0)
            .map_err(keyring_error)
    }

    fn delete(&self, account: &str) -> Result<(), DbError> {
        if !self.available() {
            return Ok(());
        }
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(keyring_error(e)),
        }
    }
}

/// Secrets in memory, so tests never touch the real credential store.
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, Secret>>);

impl MemoryStore {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Secret>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SecretStore for MemoryStore {
    fn available(&self) -> bool {
        true
    }

    fn get(&self, account: &str) -> Result<Option<Secret>, DbError> {
        Ok(self.map().get(account).cloned())
    }

    fn set(&self, account: &str, secret: &Secret) -> Result<(), DbError> {
        self.map().insert(account.to_owned(), secret.clone());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), DbError> {
        self.map().remove(account);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::Secret;
    use ulid::Ulid;

    use super::{MemoryStore, SONIOX, SecretStore, db_account};

    #[test]
    fn only_memory_keeps_secrets_out_of_the_keyring() {
        assert!(!super::in_memory(None));
        assert!(super::in_memory(Some("memory".as_ref())));
        assert!(!super::in_memory(Some("keyring".as_ref())));
    }

    #[test]
    fn the_memory_store_keeps_replaces_and_deletes() {
        let store = MemoryStore::default();
        assert!(store.available());
        assert_eq!(store.get("a").unwrap(), None);
        store.set("a", &Secret("1".into())).unwrap();
        store.set("a", &Secret("2".into())).unwrap();
        store.set("b", &Secret("3".into())).unwrap();
        assert_eq!(store.get("a").unwrap(), Some(Secret("2".into())));
        store.delete("a").unwrap();
        store.delete("a").unwrap(); // an absent entry is not an error
        assert_eq!(store.get("a").unwrap(), None);
        assert_eq!(store.get("b").unwrap(), Some(Secret("3".into())));
    }

    #[test]
    fn stored_database_passwords_keep_their_account_name() {
        let id = Ulid::new();
        assert_eq!(db_account(id), format!("db/{id}"));
        assert_ne!(SONIOX, db_account(id));
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_keyring_store_is_on_where_there_is_a_backend() {
        // No call reaches the real credential store.
        assert!(super::KeyringStore.available());
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn the_keyring_store_is_off_where_there_is_no_backend() {
        use super::KeyringStore;
        let store = KeyringStore;
        let id = "a";
        assert!(!store.available());
        assert_eq!(store.get(id).unwrap(), None);
        store.delete(id).unwrap();
        assert!(store.set(id, &Secret("x".into())).is_err());
    }
}
