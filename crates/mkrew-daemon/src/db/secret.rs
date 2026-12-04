//! Where database passwords live (ADR 0123): the OS keyring in production, a map in tests.

#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::sync::{Mutex, PoisonError};

use mkrew_protocol::Secret;
use ulid::Ulid;

use super::DbError;

/// Stores one password per connection id. Calls block: run them in `spawn_blocking` when many
/// can pile up (`db.list`).
pub trait SecretStore: Send + Sync {
    /// The store works on this OS. `false` hides the Password choice in the dialog.
    fn available(&self) -> bool;
    fn get(&self, id: Ulid) -> Result<Option<Secret>, DbError>;
    fn set(&self, id: Ulid, secret: &Secret) -> Result<(), DbError>;
    /// An absent entry is `Ok`.
    fn delete(&self, id: Ulid) -> Result<(), DbError>;
}

/// The OS credential store: service `mkrew`, user `db/<id>` (Windows Credential Manager,
/// macOS Keychain). Linux has no backend (ponytail: Secret Service pulls in D-Bus; add it when
/// Linux users ask), so `available` is false there and every call but `set` is a no-op.
pub struct KeyringStore;

impl KeyringStore {
    fn entry(id: Ulid) -> Result<keyring::Entry, DbError> {
        keyring::Entry::new("mkrew", &format!("db/{id}")).map_err(keyring_error)
    }
}

fn keyring_error(e: keyring::Error) -> DbError {
    DbError::Internal(format!("OS keyring: {e}"))
}

impl SecretStore for KeyringStore {
    fn available(&self) -> bool {
        cfg!(any(windows, target_os = "macos"))
    }

    fn get(&self, id: Ulid) -> Result<Option<Secret>, DbError> {
        if !self.available() {
            return Ok(None);
        }
        match Self::entry(id)?.get_password() {
            Ok(password) => Ok(Some(Secret(password))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(keyring_error(e)),
        }
    }

    fn set(&self, id: Ulid, secret: &Secret) -> Result<(), DbError> {
        if !self.available() {
            return Err(DbError::Internal(
                "The OS keyring is not available on this system.".into(),
            ));
        }
        Self::entry(id)?
            .set_password(&secret.0)
            .map_err(keyring_error)
    }

    fn delete(&self, id: Ulid) -> Result<(), DbError> {
        if !self.available() {
            return Ok(());
        }
        match Self::entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(keyring_error(e)),
        }
    }
}

/// Passwords in memory, so tests never touch the real credential store.
#[cfg(test)]
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<Ulid, Secret>>);

#[cfg(test)]
impl MemoryStore {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<Ulid, Secret>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
impl SecretStore for MemoryStore {
    fn available(&self) -> bool {
        true
    }

    fn get(&self, id: Ulid) -> Result<Option<Secret>, DbError> {
        Ok(self.map().get(&id).cloned())
    }

    fn set(&self, id: Ulid, secret: &Secret) -> Result<(), DbError> {
        self.map().insert(id, secret.clone());
        Ok(())
    }

    fn delete(&self, id: Ulid) -> Result<(), DbError> {
        self.map().remove(&id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::Secret;
    use ulid::Ulid;

    use super::{MemoryStore, SecretStore};

    #[test]
    fn the_memory_store_keeps_replaces_and_deletes() {
        let store = MemoryStore::default();
        let (id, other) = (Ulid::new(), Ulid::new());
        assert!(store.available());
        assert_eq!(store.get(id).unwrap(), None);

        store.set(id, &Secret("a".into())).unwrap();
        store.set(id, &Secret("b".into())).unwrap();
        store.set(other, &Secret("c".into())).unwrap();
        assert_eq!(store.get(id).unwrap(), Some(Secret("b".into())));

        store.delete(id).unwrap();
        store.delete(id).unwrap(); // an absent entry is not an error
        assert_eq!(store.get(id).unwrap(), None);
        assert_eq!(store.get(other).unwrap(), Some(Secret("c".into())));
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
        let id = Ulid::new();
        assert!(!store.available());
        assert_eq!(store.get(id).unwrap(), None);
        store.delete(id).unwrap();
        assert!(store.set(id, &Secret("x".into())).is_err());
    }
}
