//! The PostgreSQL engine: tokio-postgres over rustls (ring). One client per pane behind a
//! tokio mutex (a transaction needs `&mut Client`); the connection future runs in its own task
//! and marks the engine closed when it ends.
//!
//! Stop is an epoch: a request reads it before it waits for the client lock and returns
//! `Cancelled` once it has moved; `cancel` bumps it and sends a cancel request to the server.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use mkrew_core::db::{Dialect, Param, count_sql, page_sql, split_statements, text_cell};
use mkrew_protocol::{
    Cell, DB_CELL_BYTES_MAX, DB_QUERY_ROWS_MAX, DB_REPLY_BYTES_MAX, DbColumn, DbEdit, DbOutcome,
    DbPage, DbPageParams, DbQueryReply, DbRow, DbSsl, DbStatement, DbTable, DbTableRef,
    DbWriteReply,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio::sync::MutexGuard;
use tokio_postgres::config::SslMode;
use tokio_postgres::error::{ErrorPosition, SqlState};
use tokio_postgres::types::{ToSql, Type};
use tokio_postgres::{CancelToken, Client, Config, NoTls, Row, SimpleQueryMessage, Transaction};
use tokio_postgres_rustls::MakeRustlsConnect;

use super::DbError;
use super::engine::{
    CONNECT_TIMEOUT, COUNT_TIMEOUT, OPEN_TRANSACTION, PAGE_TIMEOUT, Shape, WriteStep, cells_bytes,
    key_len, page_shape, write_steps,
};

/// Accepts every server certificate, like libpq's `sslmode=require` (contract decision 6):
/// the connection is encrypted but the server is not authenticated. Signatures are still
/// checked with the ring algorithms, so a broken handshake fails.
#[derive(Debug)]
struct AcceptAnyCert(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for AcceptAnyCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.0)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

/// `Disable` never touches TLS; `Prefer` and `Require` go through the rustls connector.
fn uses_verifier(ssl: DbSsl) -> bool {
    matches!(ssl, DbSsl::Prefer | DbSsl::Require)
}

#[derive(Clone)]
enum Tls {
    Off,
    On(MakeRustlsConnect),
}

fn tls_for(ssl: DbSsl) -> Result<Tls, DbError> {
    if !uses_verifier(ssl) {
        return Ok(Tls::Off);
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(AcceptAnyCert(provider.signature_verification_algorithms));
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| DbError::Internal(format!("TLS setup: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Tls::On(MakeRustlsConnect::new(config)))
}

/// The error text with its causes (`tokio_postgres::Error` shows only "error connecting to
/// server" by itself). Never holds the password.
fn describe(e: &tokio_postgres::Error) -> String {
    if let Some(db) = e.as_db_error() {
        return db.message().to_owned();
    }
    let mut text = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The 1-based line, within the whole script, that a PostgreSQL error `position` (1-based, in
/// characters of the statement text) points at.
fn error_line(statement_line: u32, text: &str, position: u32) -> u32 {
    let before = text
        .chars()
        .take(position.saturating_sub(1) as usize)
        .filter(|c| *c == '\n')
        .count();
    statement_line + u32::try_from(before).unwrap_or(0)
}

/// Polls the connection until the server or the network ends it, then marks the engine closed.
fn drive<C>(connection: C, closed: Arc<AtomicBool>)
where
    C: Future<Output = Result<(), tokio_postgres::Error>> + Send + 'static,
{
    tokio::spawn(async move {
        if let Err(e) = connection.await {
            tracing::debug!("postgres connection ended: {e}");
        }
        closed.store(true, Ordering::SeqCst);
    });
}

async fn send_cancel(token: CancelToken, tls: Tls) {
    let result = match tls {
        Tls::Off => token.cancel_query(NoTls).await,
        Tls::On(make) => token.cancel_query(make).await,
    };
    if let Err(e) = result {
        tracing::debug!("cancel request failed: {e}");
    }
}

/// The SSL mode to try first and the one to retry with when that fails before the server
/// answers: `Prefer` falls back to plain, `Require` never does.
fn ssl_modes(ssl: DbSsl) -> (SslMode, Option<SslMode>) {
    match ssl {
        DbSsl::Disable => (SslMode::Disable, None),
        DbSsl::Prefer => (SslMode::Prefer, Some(SslMode::Disable)),
        DbSsl::Require => (SslMode::Require, None),
    }
}

/// One connection attempt with the SSL mode `config` holds; the connection runs in its own
/// task.
async fn open(
    config: &Config,
    tls: &Tls,
    closed: &Arc<AtomicBool>,
) -> Result<Client, tokio_postgres::Error> {
    match tls {
        Tls::On(make) if config.get_ssl_mode() != SslMode::Disable => {
            let (client, connection) = config.connect(make.clone()).await?;
            drive(connection, Arc::clone(closed));
            Ok(client)
        }
        _ => {
            let (client, connection) = config.connect(NoTls).await?;
            drive(connection, Arc::clone(closed));
            Ok(client)
        }
    }
}

/// The start of a cell's text: its first `DB_CELL_BYTES_MAX + 4` bytes (on a char boundary),
/// enough for `text_cell` to see the cell is too long without copying all of it.
fn head(value: &str) -> String {
    let mut cut = value.len().min(DB_CELL_BYTES_MAX + 4);
    while !value.is_char_boundary(cut) {
        cut -= 1;
    }
    value[..cut].to_owned()
}

/// A PostgreSQL connection opened for one pane.
pub struct PgEngine {
    client: tokio::sync::Mutex<Client>,
    cancel: CancelToken,
    tls: Tls,
    closed: Arc<AtomicBool>,
    /// Bumped by `cancel`: a request that read an older value is cancelled.
    epoch: AtomicU64,
}

impl PgEngine {
    /// Connects (TLS as `ssl` says, 10 s in all); `read_only` makes every transaction of the
    /// session read only, through the connection options so `RESET ALL` cannot undo it.
    pub async fn connect(mut config: Config, ssl: DbSsl, read_only: bool) -> Result<Self, DbError> {
        config.connect_timeout(CONNECT_TIMEOUT);
        if read_only {
            let options = match config.get_options() {
                Some(existing) => format!("{existing} -c default_transaction_read_only=on"),
                None => "-c default_transaction_read_only=on".to_owned(),
            };
            config.options(options);
        }
        let tls = tls_for(ssl)?;
        let closed = Arc::new(AtomicBool::new(false));
        let (first, fallback) = ssl_modes(ssl);
        let connecting = async {
            config.ssl_mode(first);
            let mut opened = open(&config, &tls, &closed).await;
            // libpq `prefer`: a failed TLS handshake (not a server error) retries in plain.
            if let Some(plain) = fallback
                && matches!(&opened, Err(e) if e.as_db_error().is_none())
            {
                config.ssl_mode(plain);
                opened = open(&config, &tls, &closed).await;
            }
            opened
        };
        // `connect_timeout` limits one address; this limits the whole attempt.
        let client = tokio::time::timeout(CONNECT_TIMEOUT, connecting)
            .await
            .map_err(|_| DbError::Connect("The server did not answer in time.".into()))?
            .map_err(|e| DbError::Connect(describe(&e)))?;
        let cancel = client.cancel_token();
        Ok(Self {
            client: tokio::sync::Mutex::new(client),
            cancel,
            tls,
            closed,
            epoch: AtomicU64::new(0),
        })
    }

    /// The server or the network ended the connection.
    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Stops the request running now and every request already waiting for the client; each
    /// fails with `Cancelled`. Requests made afterwards are not affected. The server is asked
    /// to cancel only while a request holds the client, so the cancel cannot reach a
    /// statement of a later request.
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if self.client.try_lock().is_err() {
            tokio::spawn(send_cancel(self.cancel.clone(), self.tls.clone()));
        }
    }

    /// Takes the client lock for a request; `start` is the epoch read before the wait.
    async fn begin(&self) -> Result<(MutexGuard<'_, Client>, u64), DbError> {
        let start = self.epoch.load(Ordering::SeqCst);
        let client = self.client.lock().await;
        self.check(start)?;
        Ok((client, start))
    }

    /// Refuses while a transaction started in Execute holds writes or is aborted: `BEGIN` would
    /// only warn, and the commit or rollback after it would end the user's transaction. This
    /// runs before `transaction()`, whose drop sends `ROLLBACK`. A transaction with no xid has
    /// written nothing, so ending it loses nothing.
    async fn refuse_open_transaction(&self, client: &Client, start: u64) -> Result<(), DbError> {
        let open = match client
            .simple_query("SELECT txid_current_if_assigned() IS NOT NULL")
            .await
        {
            Ok(messages) => messages
                .iter()
                .any(|m| matches!(m, SimpleQueryMessage::Row(row) if row.get(0) == Some("t"))),
            Err(e) if e.code() == Some(&SqlState::IN_FAILED_SQL_TRANSACTION) => true,
            Err(e) => return Err(self.error(&e, start)),
        };
        if open {
            return Err(DbError::Query(OPEN_TRANSACTION.to_owned()));
        }
        Ok(())
    }

    /// `Cancelled` when a Stop came after the request was made.
    fn check(&self, start: u64) -> Result<(), DbError> {
        if self.epoch.load(Ordering::SeqCst) == start {
            Ok(())
        } else {
            Err(DbError::Cancelled)
        }
    }

    /// A query error as the request's error: `query_canceled` is `Cancelled` when a Stop came.
    fn error(&self, e: &tokio_postgres::Error, start: u64) -> DbError {
        if e.code() == Some(&SqlState::QUERY_CANCELED) && self.check(start).is_err() {
            DbError::Cancelled
        } else if e.is_closed() {
            DbError::Connect(describe(e))
        } else {
            DbError::Query(describe(e))
        }
    }

    /// Like `error` for a page statement, which runs under `statement_timeout`: a
    /// `query_canceled` with no Stop is the timeout.
    fn page_error(&self, e: &tokio_postgres::Error, start: u64) -> DbError {
        match self.error(e, start) {
            DbError::Query(_) if e.code() == Some(&SqlState::QUERY_CANCELED) => DbError::Timeout,
            other => other,
        }
    }
}

const COLUMNS_SQL: &str = r"
SELECT n.nspname::text, c.relname::text, c.relkind::text, a.attname::text,
       format_type(a.atttypid, a.atttypmod), t.typcategory::text
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
JOIN pg_type t ON t.oid = a.atttypid
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f')
  AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND n.nspname NOT LIKE 'pg\_toast%' AND n.nspname NOT LIKE 'pg\_temp\_%'
ORDER BY 1, 2, a.attnum";

const KEYS_SQL: &str = r"
SELECT n.nspname::text, c.relname::text, a.attname::text
FROM pg_constraint con
JOIN pg_class c ON c.oid = con.conrelid
JOIN pg_namespace n ON n.oid = c.relnamespace
CROSS JOIN LATERAL unnest(con.conkey) AS k(attnum)
JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
WHERE con.contype = 'p'";

const FOREIGN_SQL: &str = r"
SELECT n.nspname::text, c.relname::text, a.attname::text
FROM pg_constraint con
JOIN pg_class c ON c.oid = con.conrelid
JOIN pg_namespace n ON n.oid = c.relnamespace
CROSS JOIN LATERAL unnest(con.conkey) AS k(attnum)
JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
WHERE con.contype = 'f'";

fn text_at(row: &Row, i: usize) -> Result<String, DbError> {
    row.try_get::<_, String>(i)
        .map_err(|e| DbError::Internal(format!("catalog column {i}: {e}")))
}

/// A text value of a page row; `octet_length` of a blob column may come as `int4`.
fn read_text(row: &Row, i: usize) -> Result<Option<String>, DbError> {
    let int4 = row
        .columns()
        .get(i)
        .is_some_and(|c| *c.type_() == Type::INT4);
    let read = if int4 {
        row.try_get::<_, Option<i32>>(i)
            .map(|n| n.map(|n| n.to_string()))
    } else {
        row.try_get::<_, Option<String>>(i)
    };
    read.map_err(|e| DbError::Internal(format!("column {i}: {e}")))
}

fn pg_cell(text: Option<String>, shape: Shape) -> Cell {
    match text {
        None => Cell::Null,
        Some(t) if shape.blob => Cell::Blob(t.parse().unwrap_or(0)),
        Some(t) if shape.number => Cell::Number(t),
        Some(t) => text_cell(t),
    }
}

/// Text and numbers bind as text (the SQL casts them), `Int` as `i64` (limit and offset).
fn pg_params(params: &[Param]) -> Vec<Box<dyn ToSql + Sync + Send>> {
    params
        .iter()
        .map(|param| -> Box<dyn ToSql + Sync + Send> {
            match param {
                Param::Null => Box::new(Option::<String>::None),
                Param::Text(s) => Box::new(s.clone()),
                Param::Int(n) => Box::new(*n),
                Param::Real(x) => Box::new(*x),
            }
        })
        .collect()
}

fn refs(params: &[Box<dyn ToSql + Sync + Send>]) -> Vec<&(dyn ToSql + Sync)> {
    params.iter().map(|p| &**p as &(dyn ToSql + Sync)).collect()
}

fn pg_rows(rows: &[Row], shape: &[Shape], keys: usize) -> Result<(Vec<DbRow>, bool), DbError> {
    let mut out = Vec::with_capacity(rows.len());
    let mut bytes = 0usize;
    for row in rows {
        if bytes > DB_REPLY_BYTES_MAX {
            return Ok((out, true));
        }
        let mut cells = Vec::with_capacity(shape.len());
        for (i, shape) in shape.iter().enumerate() {
            cells.push(pg_cell(read_text(row, i)?, *shape));
        }
        bytes += cells_bytes(&cells);
        let rest = cells.split_off(keys);
        out.push(DbRow {
            key: cells,
            cells: rest,
        });
    }
    Ok((out, false))
}

impl PgEngine {
    /// Every table and view outside the system schemas.
    pub async fn tables(&self) -> Result<Vec<DbTable>, DbError> {
        let (client, start) = self.begin().await?;
        let columns = client
            .query(COLUMNS_SQL, &[])
            .await
            .map_err(|e| self.error(&e, start))?;
        let keys = client
            .query(KEYS_SQL, &[])
            .await
            .map_err(|e| self.error(&e, start))?;
        let foreign = client
            .query(FOREIGN_SQL, &[])
            .await
            .map_err(|e| self.error(&e, start))?;
        let triple = |row: &Row| -> Result<(String, String, String), DbError> {
            Ok((text_at(row, 0)?, text_at(row, 1)?, text_at(row, 2)?))
        };
        let keys: HashSet<_> = keys.iter().map(triple).collect::<Result<_, _>>()?;
        let foreign: HashSet<_> = foreign.iter().map(triple).collect::<Result<_, _>>()?;

        let mut tables: Vec<DbTable> = Vec::new();
        let mut kinds: Vec<String> = Vec::new();
        for row in &columns {
            let (schema, name, kind) = (text_at(row, 0)?, text_at(row, 1)?, text_at(row, 2)?);
            let reference = DbTableRef {
                schema: Some(schema.clone()),
                name: name.clone(),
            };
            // Rows are ordered by schema and table, so a table's columns are contiguous.
            if tables.last().is_none_or(|t| t.table != reference) {
                tables.push(DbTable {
                    table: reference,
                    view: kind == "v" || kind == "m",
                    columns: Vec::new(),
                    rowid: false,
                    editable: false,
                });
                kinds.push(kind);
            }
            let column = text_at(row, 3)?;
            let type_name = text_at(row, 4)?;
            let category = text_at(row, 5)?;
            let id = (schema, name, column.clone());
            if let Some(table) = tables.last_mut() {
                table.columns.push(DbColumn {
                    key: keys.contains(&id),
                    foreign: foreign.contains(&id),
                    number: category == "N",
                    blob: type_name == "bytea",
                    name: column,
                    type_name,
                });
            }
        }
        for (table, kind) in tables.iter_mut().zip(&kinds) {
            let has_key = table.columns.iter().any(|c| c.key);
            table.editable = (kind == "r" || kind == "p") && has_key;
        }
        Ok(tables)
    }

    /// One page of rows and the count behind the same filters, in one read transaction. The
    /// server's `statement_timeout` is set per statement, so the clocks run only while that
    /// statement runs, not while the page waits for the client: the rows stop after
    /// [`PAGE_TIMEOUT`] (`Timeout`), the count after [`COUNT_TIMEOUT`] (`total: None`). No
    /// client-side cancel is involved, so a timeout cannot reach another statement.
    pub async fn page(&self, table: &DbTable, page: &DbPageParams) -> Result<DbPage, DbError> {
        let select = page_sql(Dialect::Postgres, table, page)?;
        let count = count_sql(Dialect::Postgres, table, page)?;
        let shape = page_shape(table);
        let keys = key_len(table);
        let (mut client, start) = self.begin().await?;
        self.refuse_open_transaction(&client, start).await?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| self.error(&e, start))?;

        self.limit(&tx, PAGE_TIMEOUT, start).await?;
        let bound = pg_params(&select.params);
        let rows = tx
            .query(&select.text, &refs(&bound))
            .await
            .map_err(|e| self.page_error(&e, start))?;
        let (rows, truncated) = pg_rows(&rows, &shape, keys)?;
        self.check(start)?;

        // The count of a huge table can be slow: past COUNT_TIMEOUT the page shows "of many".
        self.limit(&tx, COUNT_TIMEOUT, start).await?;
        let bound = pg_params(&count.params);
        let counted = tx.query_one(&count.text, &refs(&bound)).await;
        let total = match counted {
            Ok(row) => {
                let n: i64 = row
                    .try_get(0)
                    .map_err(|e| DbError::Internal(format!("count: {e}")))?;
                Some(u64::try_from(n).unwrap_or(0))
            }
            Err(e) => match self.page_error(&e, start) {
                DbError::Timeout => None,
                other => return Err(other),
            },
        };
        // After a timeout the transaction is aborted: roll back, else commit (read only).
        let ended = if total.is_some() {
            tx.commit().await
        } else {
            tx.rollback().await
        };
        ended.map_err(|e| self.error(&e, start))?;
        let columns = table.columns.iter().map(|c| c.name.clone()).collect();
        Ok(DbPage {
            columns,
            rows,
            total,
            truncated,
        })
    }

    /// `SET LOCAL statement_timeout` for the next statement of `tx`.
    async fn limit(
        &self,
        tx: &Transaction<'_>,
        after: Duration,
        start: u64,
    ) -> Result<(), DbError> {
        tx.batch_execute(&format!(
            "SET LOCAL statement_timeout = {}",
            after.as_millis()
        ))
        .await
        .map_err(|e| self.error(&e, start))
    }

    /// Runs a script statement by statement and stops after the first error. `bytes` is one
    /// budget for the whole reply: once it is spent, later row statements return no rows and
    /// `truncated`.
    pub async fn query(&self, sql: &str) -> Result<DbQueryReply, DbError> {
        let (client, start) = self.begin().await?;
        let mut statements = Vec::new();
        let mut bytes = 0usize;
        for statement in split_statements(sql) {
            self.check(start)?;
            let text = sql.get(statement.range.clone()).unwrap_or_default().trim();
            let started = Instant::now();
            let outcome = match self.run_statement(&client, text, &mut bytes).await {
                Ok(outcome) => outcome,
                Err(e) => match self.error(&e, start) {
                    DbError::Cancelled => return Err(DbError::Cancelled),
                    _ => DbOutcome::Error(statement_error(&e, text, statement.line)),
                },
            };
            let failed = matches!(outcome, DbOutcome::Error(_));
            statements.push(DbStatement {
                line: statement.line,
                sql: text.to_owned(),
                millis: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                outcome,
            });
            if failed {
                break;
            }
        }
        Ok(DbQueryReply { statements })
    }

    /// One statement through the simple protocol (text values, any type), streamed. Past the
    /// row or byte cap the remaining rows are read and dropped, so the statement finishes
    /// normally (a `RETURNING` write is not rolled back) and the connection is clean for the
    /// next one; Stop ends a runaway statement.
    async fn run_statement(
        &self,
        client: &Client,
        text: &str,
        bytes: &mut usize,
    ) -> Result<DbOutcome, tokio_postgres::Error> {
        let stream = client.simple_query_raw(text).await?;
        let mut stream = std::pin::pin!(stream);
        let mut columns: Option<Vec<String>> = None;
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let (mut affected, mut truncated) = (0u64, false);
        // An error ends the loop (`?`), so a closed connection cannot spin it.
        while let Some(message) = stream.next().await {
            match message? {
                SimpleQueryMessage::RowDescription(described) => {
                    columns = Some(described.iter().map(|c| c.name().to_owned()).collect());
                }
                SimpleQueryMessage::Row(row) => {
                    if truncated {
                        continue;
                    }
                    if rows.len() >= DB_QUERY_ROWS_MAX || *bytes > DB_REPLY_BYTES_MAX {
                        truncated = true;
                        continue;
                    }
                    let cells = (0..row.len())
                        .map(|i| {
                            row.try_get(i)
                                .map(|v| v.map_or(Cell::Null, |v| text_cell(head(v))))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    *bytes += cells_bytes(&cells);
                    rows.push(cells);
                }
                SimpleQueryMessage::CommandComplete(n) => affected = n,
                // The enum may grow; whatever else arrives carries no data we show.
                _ => {}
            }
        }
        Ok(match columns {
            Some(columns) => DbOutcome::Rows {
                columns,
                rows,
                truncated,
            },
            None => DbOutcome::Affected(affected),
        })
    }

    /// Applies the edits in one transaction; a Stop between two edits rolls all back.
    pub async fn write(
        &self,
        tables: &[DbTable],
        edits: &[DbEdit],
    ) -> Result<DbWriteReply, DbError> {
        let steps = write_steps(Dialect::Postgres, tables, edits)?;
        let (mut client, start) = self.begin().await?;
        self.refuse_open_transaction(&client, start).await?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| self.error(&e, start))?;
        for (index, step) in steps.iter().enumerate() {
            self.check(start)?;
            let bound = pg_params(&step.update.params);
            let changed = tx
                .execute(&step.update.text, &refs(&bound))
                .await
                .map_err(|e| self.error(&e, start))?;
            if changed != 1 {
                tx.rollback().await.map_err(|e| self.error(&e, start))?;
                let current = self.current(&client, step, start).await?;
                return Ok(DbWriteReply::Conflict { index, current });
            }
        }
        tx.commit().await.map_err(|e| self.error(&e, start))?;
        Ok(DbWriteReply::Written)
    }

    /// The cell's value now (after the rollback); `None` when the row is gone.
    async fn current(
        &self,
        client: &Client,
        step: &WriteStep,
        start: u64,
    ) -> Result<Option<Cell>, DbError> {
        let bound = pg_params(&step.current.params);
        let row = client
            .query_opt(&step.current.text, &refs(&bound))
            .await
            .map_err(|e| self.error(&e, start))?;
        row.map(|row| read_text(&row, 0).map(|text| pg_cell(text, step.shape)))
            .transpose()
    }
}

/// The error text of a failed statement; with a position, the line of the script it is on.
fn statement_error(e: &tokio_postgres::Error, text: &str, statement_line: u32) -> String {
    let message = describe(e);
    match e.as_db_error().and_then(|db| db.position()) {
        Some(ErrorPosition::Original(position)) => {
            format!(
                "{message} (line {})",
                error_line(statement_line, text, *position)
            )
        }
        _ => message,
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::DbSsl;
    use rustls::client::danger::ServerCertVerifier;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};

    use super::{AcceptAnyCert, Tls, error_line, tls_for, uses_verifier};

    use mkrew_protocol::DB_CELL_BYTES_MAX;
    use tokio_postgres::config::SslMode;

    use super::{head, ssl_modes};

    #[test]
    fn the_verifier_is_used_only_for_prefer_and_require() {
        assert!(!uses_verifier(DbSsl::Disable));
        assert!(uses_verifier(DbSsl::Prefer));
        assert!(uses_verifier(DbSsl::Require));
        assert!(matches!(tls_for(DbSsl::Disable).unwrap(), Tls::Off));
        assert!(matches!(tls_for(DbSsl::Prefer).unwrap(), Tls::On(_)));
        assert!(matches!(tls_for(DbSsl::Require).unwrap(), Tls::On(_)));
    }

    #[test]
    fn the_verifier_accepts_any_certificate_and_offers_the_ring_schemes() {
        let provider = rustls::crypto::ring::default_provider();
        let verifier = AcceptAnyCert(provider.signature_verification_algorithms);
        let name = ServerName::try_from("db.local").unwrap();
        let garbage = CertificateDer::from(vec![1, 2, 3]);
        // libpq `sslmode=require` does not check the certificate either.
        assert!(
            verifier
                .verify_server_cert(&garbage, &[], &name, &[], UnixTime::now())
                .is_ok()
        );
        assert!(!verifier.supported_verify_schemes().is_empty());
    }

    #[test]
    fn an_error_position_becomes_a_line_of_the_script() {
        let text = "SELECT 1,\n  nope FROM t";
        // `nope` starts at character 13 (1-based), after one newline.
        assert_eq!(error_line(5, text, 13), 6);
        assert_eq!(error_line(5, text, 3), 5);
        assert_eq!(error_line(5, text, 0), 5);
    }

    #[test]
    fn prefer_retries_without_tls_and_the_others_do_not() {
        assert_eq!(
            ssl_modes(DbSsl::Prefer),
            (SslMode::Prefer, Some(SslMode::Disable))
        );
        assert_eq!(ssl_modes(DbSsl::Require), (SslMode::Require, None));
        assert_eq!(ssl_modes(DbSsl::Disable), (SslMode::Disable, None));
    }

    #[test]
    fn a_head_keeps_a_char_boundary_just_past_the_cell_limit() {
        let text = "é".repeat(DB_CELL_BYTES_MAX);
        let cut = head(&text);
        assert!(cut.len() > DB_CELL_BYTES_MAX && cut.len() <= DB_CELL_BYTES_MAX + 4);
        assert!(text.starts_with(&cut));
        assert_eq!(head("short"), "short");
    }
}
