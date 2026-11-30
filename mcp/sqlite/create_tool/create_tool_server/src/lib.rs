use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value as JsonValue};
use tokio::net::TcpListener;
use tracing::{debug, info, warn};

const DEFAULT_MAX_ROWS: usize = 100;
const HARD_MAX_ROWS: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub mutating: bool,
    pub write_enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReadQueryRequest {
    pub sql: String,
    #[serde(default)]
    pub max_rows: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadQueryResponse {
    pub columns: Vec<String>,
    pub row_count: usize,
    pub truncated: bool,
    pub duration_ms: u128,
    pub rows: Vec<JsonValue>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WriteQueryRequest {
    pub sql: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteQueryResponse {
    pub rows_affected: usize,
    pub last_insert_rowid: i64,
    pub duration_ms: u128,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CallToolRequest {
    pub name: String,
    #[serde(default)]
    pub arguments: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallToolResponse {
    pub tool: String,
    pub is_error: bool,
    pub result: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ErrorResponse {
    error: String,
}

fn sql_value_to_json(val: ValueRef<'_>) -> JsonValue {
    match val {
        ValueRef::Null => JsonValue::Null,
        ValueRef::Integer(i) => JsonValue::Number(Number::from(i)),
        ValueRef::Real(f) => Number::from_f64(f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        ValueRef::Text(bytes) => JsonValue::String(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => JsonValue::String(format!("<blob {} bytes>", bytes.len())),
    }
}

/// Strips SQL line (`--`) and block (`/* ... */`) comments outside string literals
/// before inspecting SQL keywords.
fn strip_sql_comments(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.char_indices().peekable();
    let mut in_single = false;
    let mut in_double = false;

    while let Some((_idx, ch)) = chars.next() {
        if in_single {
            out.push(ch);
            if ch == '\'' {
                if let Some(&(_, '\'')) = chars.peek() {
                    out.push('\'');
                    chars.next();
                } else {
                    in_single = false;
                }
            }
            continue;
        }

        if in_double {
            out.push(ch);
            if ch == '"' {
                if let Some(&(_, '"')) = chars.peek() {
                    out.push('"');
                    chars.next();
                } else {
                    in_double = false;
                }
            }
            continue;
        }

        if ch == '\'' {
            in_single = true;
            out.push(ch);
        } else if ch == '"' {
            in_double = true;
            out.push(ch);
        } else if ch == '-' {
            if let Some(&(_, '-')) = chars.peek() {
                chars.next();
                while let Some((_, c)) = chars.next() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            } else {
                out.push(ch);
            }
        } else if ch == '/' {
            if let Some(&(_, '*')) = chars.peek() {
                chars.next();
                while let Some((_, c)) = chars.next() {
                    if c == '*' {
                        if let Some(&(_, '/')) = chars.peek() {
                            chars.next();
                            out.push(' ');
                            break;
                        }
                    }
                }
            } else {
                out.push(ch);
            }
        } else {
            out.push(ch);
        }
    }

    out
}

fn contains_forbidden_keyword(upper_sql: &str, keyword: &str) -> bool {
    let kw_bytes = keyword.as_bytes();
    let src_bytes = upper_sql.as_bytes();
    if src_bytes.len() < kw_bytes.len() {
        return false;
    }

    let mut i = 0;
    while i + kw_bytes.len() <= src_bytes.len() {
        if &src_bytes[i..i + kw_bytes.len()] == kw_bytes {
            let before_ok = i == 0
                || !(src_bytes[i - 1].is_ascii_alphanumeric() || src_bytes[i - 1] == b'_');
            let after_idx = i + kw_bytes.len();
            let after_ok = after_idx == src_bytes.len()
                || !(src_bytes[after_idx].is_ascii_alphanumeric() || src_bytes[after_idx] == b'_');
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

pub fn validate_read_only_sql(sql: &str) -> Result<String> {
    let cleaned = strip_sql_comments(sql);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        anyhow::bail!("SQL query cannot be empty");
    }

    let without_trailing_semi = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    if without_trailing_semi.contains(';') {
        anyhow::bail!("Multiple SQL statements are not allowed in read_query");
    }

    let upper = without_trailing_semi.to_ascii_uppercase();
    let starts_ok = upper.starts_with("SELECT ")
        || upper.starts_with("SELECT\n")
        || upper.starts_with("SELECT\t")
        || upper == "SELECT"
        || upper.starts_with("WITH ")
        || upper.starts_with("WITH\n")
        || upper.starts_with("WITH\t");

    if !starts_ok {
        anyhow::bail!("read_query only allows SELECT or WITH read-only statements");
    }

    const FORBIDDEN: &[&str] = &[
        "INSERT", "UPDATE", "DELETE", "DROP", "ALTER", "CREATE", "REPLACE", "ATTACH",
        "DETACH", "VACUUM", "REINDEX", "PRAGMA", "BEGIN", "COMMIT", "ROLLBACK", "SAVEPOINT",
    ];

    for kw in FORBIDDEN {
        if contains_forbidden_keyword(&upper, kw) {
            anyhow::bail!("Forbidden SQL keyword '{kw}' in read_query");
        }
    }

    Ok(without_trailing_semi.to_string())
}

pub fn validate_write_sql(sql: &str) -> Result<String> {
    let cleaned = strip_sql_comments(sql);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        anyhow::bail!("SQL query cannot be empty");
    }

    let without_trailing_semi = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    if without_trailing_semi.contains(';') {
        anyhow::bail!("Multiple SQL statements are not allowed in write_query");
    }

    let upper = without_trailing_semi.to_ascii_uppercase();
    let starts_ok = upper.starts_with("INSERT ")
        || upper.starts_with("INSERT\n")
        || upper.starts_with("UPDATE ")
        || upper.starts_with("UPDATE\n")
        || upper.starts_with("DELETE ")
        || upper.starts_with("DELETE\n");

    if !starts_ok {
        anyhow::bail!("write_query only allows single INSERT, UPDATE, or DELETE statements");
    }

    const FORBIDDEN_DDL: &[&str] = &[
        "DROP", "ALTER", "CREATE", "ATTACH", "DETACH", "VACUUM", "REINDEX", "PRAGMA",
    ];
    for kw in FORBIDDEN_DDL {
        if contains_forbidden_keyword(&upper, kw) {
            anyhow::bail!("Forbidden DDL/PRAGMA keyword '{kw}' in write_query");
        }
    }

    Ok(without_trailing_semi.to_string())
}

pub fn open_sqlite_store_conn(db_path: &Path, allow_write: bool) -> Result<Connection> {
    let flags = if allow_write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };

    let conn = Connection::open_with_flags(db_path, flags)
        .with_context(|| format!("Failed to open SQLite database at {}", db_path.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;

    if allow_write {
        conn.execute_batch("PRAGMA query_only = OFF; PRAGMA foreign_keys = ON;")?;
    } else {
        conn.execute_batch("PRAGMA query_only = ON; PRAGMA foreign_keys = ON;")?;
    }

    Ok(conn)
}

pub fn execute_read_query(
    conn: &Connection,
    sql: &str,
    max_rows: Option<usize>,
) -> Result<ReadQueryResponse> {
    let clean_sql = validate_read_only_sql(sql)?;
    let limit = max_rows.unwrap_or(DEFAULT_MAX_ROWS).clamp(1, HARD_MAX_ROWS);

    let start = Instant::now();
    let wrapped_sql = format!("SELECT * FROM ({clean_sql}) AS _q LIMIT {}", limit + 1);
    let mut stmt = conn.prepare(&wrapped_sql)?;

    let columns: Vec<String> = stmt.column_names().map(ToString::to_string).collect();
    let mut rows_out: Vec<JsonValue> = Vec::with_capacity(limit.min(256));
    let mut truncated = false;

    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if rows_out.len() == limit {
            truncated = true;
            break;
        }
        let mut obj = Map::new();
        for (idx, col_name) in columns.iter().enumerate() {
            let v = row.get_ref(idx)?;
            obj.insert(col_name.clone(), sql_value_to_json(v));
        }
        rows_out.push(JsonValue::Object(obj));
    }

    let row_count = rows_out.len();
    let duration_ms = start.elapsed().as_millis();

    Ok(ReadQueryResponse {
        columns,
        row_count,
        truncated,
        duration_ms,
        rows: rows_out,
    })
}

pub fn execute_write_query(
    conn: &Connection,
    allow_write: bool,
    sql: &str,
) -> Result<WriteQueryResponse> {
    if !allow_write {
        anyhow::bail!("write_query is disabled (server started in read-only mode; pass --allow-write to enable)");
    }

    let clean_sql = validate_write_sql(sql)?;
    let start = Instant::now();
    let rows_affected = conn.execute(&clean_sql, [])?;
    let last_insert_rowid = conn.last_insert_rowid();
    let duration_ms = start.elapsed().as_millis();

    Ok(WriteQueryResponse {
        rows_affected,
        last_insert_rowid,
        duration_ms,
    })
}

#[derive(Clone)]
pub struct SqliteToolStore {
    db_path: PathBuf,
    allow_write: bool,
    conn: Arc<Mutex<Connection>>,
}

impl SqliteToolStore {
    pub fn new(db_path: impl AsRef<Path>, allow_write: bool) -> Result<Self> {
        let path_buf = db_path.as_ref().to_path_buf();
        let conn = open_sqlite_store_conn(&path_buf, allow_write)?;
        info!(
            path = %path_buf.display(),
            allow_write,
            "Opened SQLite store for tools"
        );
        Ok(Self {
            db_path: path_buf,
            allow_write,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn allow_write(&self) -> bool {
        self.allow_write
    }

    pub fn available_tools(&self) -> Vec<ToolDescriptor> {
        vec![
            ToolDescriptor {
                name: "read_query".to_string(),
                description: "Execute a safe read-only SQLite SELECT or WITH query with row limits.".to_string(),
                mutating: false,
                write_enabled: true,
            },
            ToolDescriptor {
                name: "write_query".to_string(),
                description: "Execute an INSERT, UPDATE, or DELETE statement when write mode is enabled.".to_string(),
                mutating: true,
                write_enabled: self.allow_write,
            },
        ]
    }

    pub async fn read_query(
        &self,
        sql: String,
        max_rows: Option<usize>,
    ) -> Result<ReadQueryResponse> {
        let conn_arc = Arc::clone(&self.conn);
        debug!(db = %self.db_path.display(), max_rows = ?max_rows, "Executing read_query tool");
        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            execute_read_query(&conn, &sql, max_rows)
        })
        .await?
    }

    pub async fn write_query(&self, sql: String) -> Result<WriteQueryResponse> {
        let conn_arc = Arc::clone(&self.conn);
        let allow_write = self.allow_write;
        warn!(db = %self.db_path.display(), allow_write, "Executing write_query tool");
        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            execute_write_query(&conn, allow_write, &sql)
        })
        .await?
    }

    pub async fn call_tool(&self, req: CallToolRequest) -> CallToolResponse {
        match req.name.as_str() {
            "read_query" => {
                let parsed: Result<ReadQueryRequest> = serde_json::from_value(req.arguments)
                    .context("Invalid arguments for read_query (expected { sql, max_rows? })");
                match parsed {
                    Ok(args) => match self.read_query(args.sql, args.max_rows).await {
                        Ok(res) => CallToolResponse {
                            tool: req.name,
                            is_error: false,
                            result: serde_json::to_value(res).unwrap_or(JsonValue::Null),
                        },
                        Err(err) => CallToolResponse {
                            tool: req.name,
                            is_error: true,
                            result: serde_json::json!({ "error": err.to_string() }),
                        },
                    },
                    Err(err) => CallToolResponse {
                        tool: req.name,
                        is_error: true,
                        result: serde_json::json!({ "error": err.to_string() }),
                    },
                }
            }
            "write_query" => {
                let parsed: Result<WriteQueryRequest> = serde_json::from_value(req.arguments)
                    .context("Invalid arguments for write_query (expected { sql })");
                match parsed {
                    Ok(args) => match self.write_query(args.sql).await {
                        Ok(res) => CallToolResponse {
                            tool: req.name,
                            is_error: false,
                            result: serde_json::to_value(res).unwrap_or(JsonValue::Null),
                        },
                        Err(err) => CallToolResponse {
                            tool: req.name,
                            is_error: true,
                            result: serde_json::json!({ "error": err.to_string() }),
                        },
                    },
                    Err(err) => CallToolResponse {
                        tool: req.name,
                        is_error: true,
                        result: serde_json::json!({ "error": err.to_string() }),
                    },
                }
            }
            other => CallToolResponse {
                tool: other.to_string(),
                is_error: true,
                result: serde_json::json!({ "error": format!("Unknown tool '{other}'") }),
            },
        }
    }
}

fn error_response(err: anyhow::Error) -> axum::response::Response {
    let msg = err.to_string();
    let status = if msg.contains("disabled")
        || msg.contains("Forbidden")
        || msg.contains("only allows")
        || msg.contains("Multiple SQL")
    {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, Json(ErrorResponse { error: msg })).into_response()
}

async fn handle_list_tools(State(store): State<SqliteToolStore>) -> impl IntoResponse {
    (StatusCode::OK, Json(store.available_tools()))
}

async fn handle_read_query(
    State(store): State<SqliteToolStore>,
    Json(req): Json<ReadQueryRequest>,
) -> impl IntoResponse {
    match store.read_query(req.sql, req.max_rows).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_write_query(
    State(store): State<SqliteToolStore>,
    Json(req): Json<WriteQueryRequest>,
) -> impl IntoResponse {
    match store.write_query(req.sql).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_call_tool(
    State(store): State<SqliteToolStore>,
    Json(req): Json<CallToolRequest>,
) -> impl IntoResponse {
    let resp = store.call_tool(req).await;
    let status = if resp.is_error {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    };
    (status, Json(resp)).into_response()
}

pub fn build_router(store: SqliteToolStore) -> Router {
    Router::new()
        .route("/tools", get(handle_list_tools))
        .route("/tools/call", post(handle_call_tool))
        .route("/tools/read_query", post(handle_read_query))
        .route("/tools/write_query", post(handle_write_query))
        .with_state(store)
}

pub async fn run_server(store: SqliteToolStore, addr: SocketAddr) -> Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind tool server to {addr}"))?;
    info!(%addr, "SQLite tool server listening");
    axum::serve(listener, build_router(store)).await?;
    Ok(())
}