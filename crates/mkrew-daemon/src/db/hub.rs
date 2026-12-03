//! One engine per open Database pane (ADR 0123), opened on the pane's first request and
//! closed with the pane.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mkrew_protocol::{DbTable, DbTarget};
use ulid::Ulid;

use super::engine::Engine;
use super::secret::SecretStore;
use super::{DbError, Resolved};

/// What a pane holds: its engine and the tables it last read (`db.page` and `db.write` need
/// the table definitions).
struct PaneConn {
    connection: Ulid,
    engine: Arc<Engine>,
    tables: Mutex<Option<Arc<Vec<DbTable>>>>,
}

impl PaneConn {
    fn tables(&self) -> MutexGuard<'_, Option<Arc<Vec<DbTable>>>> {
        self.tables.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct DbHub {
    panes: Mutex<HashMap<Ulid, Arc<PaneConn>>>,
    secrets: Arc<dyn SecretStore>,
}

impl DbHub {
    pub fn new(secrets: Arc<dyn SecretStore>) -> DbHub {
        DbHub {
            panes: Mutex::new(HashMap::new()),
            secrets,
        }
    }

    pub fn secrets(&self) -> &dyn SecretStore {
        self.secrets.as_ref()
    }

    fn panes(&self) -> MutexGuard<'_, HashMap<Ulid, Arc<PaneConn>>> {
        self.panes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The pane's live pane on `target.connection`.
    fn live(&self, target: DbTarget) -> Option<Arc<PaneConn>> {
        let panes = self.panes();
        let pane = panes.get(&target.pane)?;
        (pane.connection == target.connection && !pane.engine.closed()).then(|| Arc::clone(pane))
    }

    /// The pane's engine, connecting on first use, after the engine closed, or when the pane
    /// points at another connection. `resolved` runs only when a connection is needed.
    pub async fn engine(
        &self,
        target: DbTarget,
        resolved: impl FnOnce() -> Result<Resolved, DbError>,
    ) -> Result<Arc<Engine>, DbError> {
        if let Some(pane) = self.live(target) {
            return Ok(Arc::clone(&pane.engine));
        }
        let engine = Arc::new(Engine::connect(resolved()?).await?);
        let mut panes = self.panes();
        // Two requests of one pane can both connect; the first one in wins.
        if let Some(existing) = panes.get(&target.pane)
            && existing.connection == target.connection
            && !existing.engine.closed()
        {
            return Ok(Arc::clone(&existing.engine));
        }
        panes.insert(
            target.pane,
            Arc::new(PaneConn {
                connection: target.connection,
                engine: Arc::clone(&engine),
                tables: Mutex::new(None),
            }),
        );
        Ok(engine)
    }

    /// The tables the pane read last, if it read any.
    pub fn cached_tables(&self, pane: Ulid) -> Option<Arc<Vec<DbTable>>> {
        let found = self.panes().get(&pane).map(Arc::clone)?;
        found.tables().clone()
    }

    pub fn set_tables(&self, pane: Ulid, tables: Arc<Vec<DbTable>>) {
        let found = self.panes().get(&pane).map(Arc::clone);
        if let Some(found) = found {
            *found.tables() = Some(tables);
        }
    }

    /// Stops the pane's running request (`db.cancel`).
    pub fn cancel(&self, pane: Ulid) {
        let found = self.panes().get(&pane).map(Arc::clone);
        if let Some(found) = found {
            found.engine.cancel();
        }
    }

    /// Closes the pane's engine, stopping what it runs.
    pub fn close(&self, pane: Ulid) {
        let removed = self.panes().remove(&pane);
        if let Some(removed) = removed {
            removed.engine.cancel();
        }
    }

    /// Closes every pane on `connection` (it was edited or removed).
    pub fn close_connection(&self, connection: Ulid) {
        let removed: Vec<Arc<PaneConn>> = {
            let mut panes = self.panes();
            let ids: Vec<Ulid> = panes
                .iter()
                .filter(|(_, pane)| pane.connection == connection)
                .map(|(id, _)| *id)
                .collect();
            ids.iter().filter_map(|id| panes.remove(id)).collect()
        };
        for pane in removed {
            pane.engine.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use mkrew_protocol::{DbOutcome, DbTarget};
    use ulid::Ulid;

    use super::DbHub;
    use crate::db::secret::MemoryStore;
    use crate::db::{DbError, Resolved};

    fn sqlite_file(dir: &std::path::Path) -> std::path::PathBuf {
        let path = dir.join("hub.db");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY)")
            .unwrap();
        path
    }

    #[tokio::test]
    async fn a_pane_keeps_one_engine_until_it_or_its_connection_closes() {
        let dir = tempfile::tempdir().unwrap();
        let path = sqlite_file(dir.path());
        let hub = DbHub::new(Arc::new(MemoryStore::default()));
        let calls = AtomicUsize::new(0);
        let resolved = || {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(Resolved::Sqlite {
                path: path.clone(),
                read_only: false,
            })
        };
        let connection = Ulid::new();
        let one = DbTarget {
            pane: Ulid::new(),
            connection,
        };
        let two = DbTarget {
            pane: Ulid::new(),
            connection,
        };

        let a = hub.engine(one, resolved).await.unwrap();
        let b = hub.engine(one, resolved).await.unwrap();
        assert!(Arc::ptr_eq(&a, &b), "the second request reuses the engine");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "and does not resolve again"
        );

        // Closing the pane drops its engine and its table cache.
        hub.set_tables(one.pane, Arc::new(Vec::new()));
        assert!(hub.cached_tables(one.pane).is_some());
        hub.close(one.pane);
        assert!(hub.cached_tables(one.pane).is_none());
        let c = hub.engine(one, resolved).await.unwrap();
        assert!(!Arc::ptr_eq(&a, &c));

        // Removing the connection closes every pane on it, and only those.
        let other = hub.engine(two, resolved).await.unwrap();
        let elsewhere = DbTarget {
            pane: Ulid::new(),
            connection: Ulid::new(),
        };
        let kept = hub.engine(elsewhere, resolved).await.unwrap();
        hub.close_connection(connection);
        assert!(!Arc::ptr_eq(
            &other,
            &hub.engine(two, resolved).await.unwrap()
        ));
        assert!(Arc::ptr_eq(
            &kept,
            &hub.engine(elsewhere, resolved).await.unwrap()
        ));

        // A pane re-pointed at another connection gets a new engine.
        let moved = DbTarget {
            pane: elsewhere.pane,
            connection: Ulid::new(),
        };
        assert!(!Arc::ptr_eq(
            &kept,
            &hub.engine(moved, resolved).await.unwrap()
        ));
    }

    #[tokio::test]
    async fn a_failed_resolve_is_not_cached() {
        let hub = DbHub::new(Arc::new(MemoryStore::default()));
        let target = DbTarget {
            pane: Ulid::new(),
            connection: Ulid::new(),
        };
        let failing = || Err(DbError::Missing("PGPASSWORD is not set.".into()));
        assert!(matches!(
            hub.engine(target, failing).await,
            Err(DbError::Missing(_))
        ));
        let dir = tempfile::tempdir().unwrap();
        let path = sqlite_file(dir.path());
        let ok = || {
            Ok(Resolved::Sqlite {
                path: path.clone(),
                read_only: false,
            })
        };
        assert!(
            hub.engine(target, ok).await.is_ok(),
            "the next request tries again"
        );
    }

    /// The server ends the session; the next request gets a new engine (PostgreSQL only).
    #[tokio::test]
    async fn a_closed_postgres_engine_is_replaced_on_the_next_request() {
        use std::str::FromStr;
        let Ok(url) = std::env::var("MKREW_TEST_PG_URL") else {
            eprintln!("MKREW_TEST_PG_URL is not set: skipping the engine replacement test");
            return;
        };
        let config = tokio_postgres::Config::from_str(&url).unwrap();
        let ssl = crate::db::ssl_of(config.get_ssl_mode());
        let hub = DbHub::new(Arc::new(MemoryStore::default()));
        let target = DbTarget {
            pane: Ulid::new(),
            connection: Ulid::new(),
        };
        let resolved = || {
            Ok(Resolved::Postgres {
                config: config.clone(),
                ssl,
                read_only: false,
            })
        };

        let first = hub.engine(target, resolved).await.unwrap();
        let _ = first
            .query("SELECT pg_terminate_backend(pg_backend_pid())")
            .await;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !first.closed() {
            assert!(
                Instant::now() < deadline,
                "the engine never reported closed"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let second = hub.engine(target, resolved).await.unwrap();
        assert!(!Arc::ptr_eq(&first, &second) && !second.closed());
        let reply = second.query("SELECT 1").await.unwrap();
        assert!(matches!(
            reply.statements[0].outcome,
            DbOutcome::Rows { .. }
        ));
    }
}
