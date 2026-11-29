use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tracing::{debug, info};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnInfo {
    pub cid: i32,
    pub name: String,
    #[serde(rename = "type")]
    pub col_type: String,
    pub not_null: bool,
    pub default_value: Option<String>,
    pub primary_key_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForeignKeyInfo {
    pub id: i32,
    pub seq: i32,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub on_update: String,
    pub on_delete: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexInfo {
    pub seq: i32,
    pub name: String,
    pub unique: bool,
    pub origin: String,
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableSchema {
    pub name: String,
    pub row_count: i64,
    pub columns: Vec<ColumnInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
    pub indexes: Vec<IndexInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseSchema {
    pub db_path: String,
    pub read_only: bool,
    pub foreign_keys_enabled: bool,
    pub table_count: usize,
    pub tables: Vec<TableSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub read_only: bool,
    pub table_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ErrorResponse {
    error: String,
}

fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

pub fn open_sqlite_connection(db_path: &Path, read_only: bool) -> Result<Connection> {
    let flags = if read_only {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
    };

    let conn = Connection::open_with_flags(db_path, flags)
        .with_context(|| format!("Failed to open SQLite database at {}", db_path.display()))?;

    conn.busy_timeout(std::time::Duration::from_secs(5))?;

    if read_only {
        conn.execute_batch(
            "PRAGMA query_only = ON;
             PRAGMA foreign_keys = ON;",
        )?;
    } else {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
    }

    Ok(conn)
}

pub fn load_database_schema(
    conn: &Connection,
    db_path: &Path,
    read_only: bool,
) -> Result<DatabaseSchema> {
    let fk_enabled: i64 = conn.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;

    let mut table_names: Vec<String> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT name
             FROM sqlite_master
             WHERE type = 'table'
               AND name NOT LIKE 'sqlite_%'
             ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        for r in rows {
            table_names.push(r?);
        }
    }

    let mut tables = Vec::with_capacity(table_names.len());
    for table_name in table_names {
        let quoted = quote_ident(&table_name);

        let row_count: i64 = {
            let sql = format!("SELECT COUNT(*) FROM {quoted}");
            conn.query_row(&sql, [], |row| row.get(0))
                .with_context(|| format!("Failed counting rows in table '{table_name}'"))?
        };

        let mut columns = Vec::new();
        {
            let pragma_sql = format!("PRAGMA table_info({quoted})");
            let mut stmt = conn.prepare(&pragma_sql)?;
            let rows = stmt.query_map([], |row| {
                Ok(ColumnInfo {
                    cid: row.get(0)?,
                    name: row.get(1)?,
                    col_type: row.get(2)?,
                    not_null: row.get::<_, i32>(3)? != 0,
                    default_value: row.get(4)?,
                    primary_key_order: row.get(5)?,
                })
            })?;
            for c in rows {
                columns.push(c?);
            }
        }

        let mut foreign_keys = Vec::new();
        {
            let pragma_sql = format!("PRAGMA foreign_key_list({quoted})");
            let mut stmt = conn.prepare(&pragma_sql)?;
            let rows = stmt.query_map([], |row| {
                Ok(ForeignKeyInfo {
                    id: row.get(0)?,
                    seq: row.get(1)?,
                    to_table: row.get(2)?,
                    from_column: row.get(3)?,
                    to_column: row.get(4)?,
                    on_update: row.get(5)?,
                    on_delete: row.get(6)?,
                })
            })?;
            for fk in rows {
                foreign_keys.push(fk?);
            }
        }

        let mut indexes = Vec::new();
        {
            let pragma_sql = format!("PRAGMA index_list({quoted})");
            let mut stmt = conn.prepare(&pragma_sql)?;
            let rows = stmt.query_map([], |row| {
                Ok(IndexInfo {
                    seq: row.get(0)?,
                    name: row.get(1)?,
                    unique: row.get::<_, i32>(2)? != 0,
                    origin: row.get(3)?,
                    partial: row.get::<_, i32>(4)? != 0,
                })
            })?;
            for idx in rows {
                indexes.push(idx?);
            }
        }

        debug!(
            table = %table_name,
            rows = row_count,
            cols = columns.len(),
            fks = foreign_keys.len(),
            indexes = indexes.len(),
            "Loaded table schema"
        );

        tables.push(TableSchema {
            name: table_name,
            row_count,
            columns,
            foreign_keys,
            indexes,
        });
    }

    let table_count = tables.len();
    Ok(DatabaseSchema {
        db_path: db_path.display().to_string(),
        read_only,
        foreign_keys_enabled: fk_enabled != 0,
        table_count,
        tables,
    })
}

#[derive(Clone)]
pub struct SqliteStore {
    db_path: PathBuf,
    read_only: bool,
    conn: Arc<Mutex<Connection>>,
}

impl SqliteStore {
    pub fn new(db_path: impl AsRef<Path>, read_only: bool) -> Result<Self> {
        let path_buf = db_path.as_ref().to_path_buf();
        let conn = open_sqlite_connection(&path_buf, read_only)?;
        info!(path = %path_buf.display(), read_only, "Opened SQLite store");
        Ok(Self {
            db_path: path_buf,
            read_only,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn read_only(&self) -> bool {
        self.read_only
    }

    pub async fn get_schema(&self) -> Result<DatabaseSchema> {
        let conn_arc = Arc::clone(&self.conn);
        let db_path = self.db_path.clone();
        let read_only = self.read_only;

        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            load_database_schema(&conn, &db_path, read_only)
        })
        .await?
    }

    pub async fn get_table_schema(&self, table_name: &str) -> Result<Option<TableSchema>> {
        let schema = self.get_schema().await?;
        Ok(schema.tables.into_iter().find(|t| t.name == table_name))
    }
}

async fn handle_health(State(store): State<SqliteStore>) -> impl IntoResponse {
    match store.get_schema().await {
        Ok(schema) => (
            StatusCode::OK,
            Json(HealthResponse {
                status: "ok".to_string(),
                read_only: store.read_only(),
                table_count: schema.table_count,
            }),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: err.to_string(),
            }),
        )
            .into_response(),
    }
}

async fn handle_get_schema(State(store): State<SqliteStore>) -> impl IntoResponse {
    match store.get_schema().await {
        Ok(schema) => (StatusCode::OK, Json(schema)).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: err.to_string(),
            }),
        )
            .into_response(),
    }
}

async fn handle_get_table(
    State(store): State<SqliteStore>,
    AxumPath(table_name): AxumPath<String>,
) -> impl IntoResponse {
    match store.get_table_schema(&table_name).await {
        Ok(Some(table)) => (StatusCode::OK, Json(table)).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: format!("Table '{table_name}' not found"),
            }),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: err.to_string(),
            }),
        )
            .into_response(),
    }
}

pub fn build_router(store: SqliteStore) -> Router {
    Router::new()
        .route("/health", get(handle_health))
        .route("/schema", get(handle_get_schema))
        .route("/tables/{name}", get(handle_get_table))
        .with_state(store)
}

pub async fn run_server(store: SqliteStore, addr: SocketAddr) -> Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind server to {addr}"))?;
    info!(%addr, "SQLite connection server listening");
    axum::serve(listener, build_router(store)).await?;
    Ok(())
}