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
use tracing::{debug, info};

const DEFAULT_PAGE: usize = 1;
const DEFAULT_PAGE_SIZE: usize = 25;
const MAX_PAGE_SIZE: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub default_page_size: usize,
    pub max_page_size: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PaginatedQueryRequest {
    pub sql: String,
    #[serde(default)]
    pub page: Option<usize>,
    #[serde(default)]
    pub page_size: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaginatedQueryResponse {
    pub columns: Vec<String>,
    pub page: usize,
    pub page_size: usize,
    pub offset: usize,
    pub row_count: usize,
    pub has_more: bool,
    pub next_page: Option<usize>,
    pub duration_ms: u128,
    pub rows: Vec<JsonValue>,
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
        anyhow::bail!("Multiple SQL statements are not allowed");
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
        anyhow::bail!("Paginated query only allows SELECT or WITH read-only statements");
    }

    const FORBIDDEN: &[&str] = &[
        "INSERT", "UPDATE", "DELETE", "DROP", "ALTER", "CREATE", "REPLACE", "ATTACH",
        "DETACH", "VACUUM", "REINDEX", "PRAGMA", "BEGIN", "COMMIT", "ROLLBACK", "SAVEPOINT",
    ];

    for kw in FORBIDDEN {
        if contains_forbidden_keyword(&upper, kw) {
            anyhow::bail!("Forbidden SQL keyword '{kw}'");
        }
    }

    Ok(without_trailing_semi.to_string())
}

pub fn open_sqlite_readonly(db_path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Failed to open SQLite database at {}", db_path.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch("PRAGMA query_only = ON; PRAGMA foreign_keys = ON;")?;
    Ok(conn)
}

pub fn execute_paginated_query(
    conn: &Connection,
    sql: &str,
    page: Option<usize>,
    page_size: Option<usize>,
) -> Result<PaginatedQueryResponse> {
    let clean_sql = validate_read_only_sql(sql)?;
    let page_num = page.unwrap_or(DEFAULT_PAGE).max(1);
    let size = page_size
        .unwrap_or(DEFAULT_PAGE_SIZE)
        .clamp(1, MAX_PAGE_SIZE);
    let offset = (page_num - 1).saturating_mul(size);
    let fetch_limit = size + 1;

    let start = Instant::now();
    let wrapped_sql = format!(
        "SELECT * FROM ({clean_sql}) AS _paged LIMIT {fetch_limit} OFFSET {offset}"
    );
    let mut stmt = conn.prepare(&wrapped_sql)?;

    let columns: Vec<String> = stmt.column_names().map(ToString::to_string).collect();
    let mut rows_out: Vec<JsonValue> = Vec::with_capacity(size.min(256));
    let mut has_more = false;

    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if rows_out.len() == size {
            has_more = true;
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
    let next_page = if has_more { Some(page_num + 1) } else { None };
    let duration_ms = start.elapsed().as_millis();

    Ok(PaginatedQueryResponse {
        columns,
        page: page_num,
        page_size: size,
        offset,
        row_count,
        has_more,
        next_page,
        duration_ms,
        rows: rows_out,
    })
}

pub fn available_tools() -> Vec<ToolDescriptor> {
    vec![ToolDescriptor {
        name: "paginated_query".to_string(),
        description: "Execute a read-only SQLite SELECT or WITH query with page/page_size pagination.".to_string(),
        default_page_size: DEFAULT_PAGE_SIZE,
        max_page_size: MAX_PAGE_SIZE,
    }]
}

#[derive(Clone)]
pub struct SqlitePaginatedStore {
    db_path: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl SqlitePaginatedStore {
    pub fn new(db_path: impl AsRef<Path>) -> Result<Self> {
        let path_buf = db_path.as_ref().to_path_buf();
        let conn = open_sqlite_readonly(&path_buf)?;
        info!(path = %path_buf.display(), "Opened read-only SQLite store for paginated tool");
        Ok(Self {
            db_path: path_buf,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub async fn paginated_query(
        &self,
        sql: String,
        page: Option<usize>,
        page_size: Option<usize>,
    ) -> Result<PaginatedQueryResponse> {
        let conn_arc = Arc::clone(&self.conn);
        debug!(db = %self.db_path.display(), page = ?page, page_size = ?page_size, "Executing paginated_query");
        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            execute_paginated_query(&conn, &sql, page, page_size)
        })
        .await?
    }

    pub async fn call_tool(&self, req: CallToolRequest) -> CallToolResponse {
        match req.name.as_str() {
            "paginated_query" => {
                let parsed: Result<PaginatedQueryRequest> = serde_json::from_value(req.arguments)
                    .context("Invalid arguments for paginated_query (expected { sql, page?, page_size? })");
                match parsed {
                    Ok(args) => {
                        match self
                            .paginated_query(args.sql, args.page, args.page_size)
                            .await
                        {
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
                        }
                    }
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
    let status = if msg.contains("Forbidden")
        || msg.contains("only allows")
        || msg.contains("Multiple SQL")
        || msg.contains("cannot be empty")
    {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, Json(ErrorResponse { error: msg })).into_response()
}

async fn handle_list_tools() -> impl IntoResponse {
    (StatusCode::OK, Json(available_tools()))
}

async fn handle_paginated_query(
    State(store): State<SqlitePaginatedStore>,
    Json(req): Json<PaginatedQueryRequest>,
) -> impl IntoResponse {
    match store
        .paginated_query(req.sql, req.page, req.page_size)
        .await
    {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_call_tool(
    State(store): State<SqlitePaginatedStore>,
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

pub fn build_router(store: SqlitePaginatedStore) -> Router {
    Router::new()
        .route("/tools", get(handle_list_tools))
        .route("/tools/call", post(handle_call_tool))
        .route("/tools/paginated_query", post(handle_paginated_query))
        .with_state(store)
}

pub async fn run_server(store: SqlitePaginatedStore, addr: SocketAddr) -> Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind paginated tool server to {addr}"))?;
    info!(%addr, "SQLite paginated tool server listening");
    axum::serve(listener, build_router(store)).await?;
    Ok(())
}