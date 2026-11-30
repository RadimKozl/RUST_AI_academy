use std::collections::HashMap;
use std::fs;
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

// ============================================================================
// 1. Configuration (config.json)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomPromptConfig {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    pub template: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_server_name")]
    pub server_name: String,
    #[serde(default = "default_server_version")]
    pub server_version: String,
    #[serde(default = "default_bind_addr")]
    pub bind_addr: String,
    #[serde(default = "default_db_path")]
    pub db_path: String,
    #[serde(default)]
    pub allow_write: bool,
    #[serde(default = "default_max_rows")]
    pub default_max_rows: usize,
    #[serde(default = "default_hard_max_rows")]
    pub hard_max_rows: usize,
    #[serde(default = "default_page_size")]
    pub default_page_size: usize,
    #[serde(default = "default_max_page_size")]
    pub max_page_size: usize,
    #[serde(default = "default_sample_rows_limit")]
    pub sample_rows_limit: usize,
    #[serde(default = "default_domain_instructions")]
    pub domain_instructions: String,
    #[serde(default)]
    pub custom_prompts: Vec<CustomPromptConfig>,
}

fn default_server_name() -> String {
    "universal-sqlite-mcp-server".to_string()
}
fn default_server_version() -> String {
    "0.1.0".to_string()
}
fn default_bind_addr() -> String {
    "127.0.0.1:3006".to_string()
}
fn default_db_path() -> String {
    r".\source\formula1_worl_championship.sqlite".to_string()
}
fn default_max_rows() -> usize {
    100
}
fn default_hard_max_rows() -> usize {
    1000
}
fn default_page_size() -> usize {
    25
}
fn default_max_page_size() -> usize {
    500
}
fn default_sample_rows_limit() -> usize {
    5
}
fn default_domain_instructions() -> String {
    "Query the connected SQLite database safely using SELECT/WITH statements.".to_string()
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            server_name: default_server_name(),
            server_version: default_server_version(),
            bind_addr: default_bind_addr(),
            db_path: default_db_path(),
            allow_write: false,
            default_max_rows: default_max_rows(),
            hard_max_rows: default_hard_max_rows(),
            default_page_size: default_page_size(),
            max_page_size: default_max_page_size(),
            sample_rows_limit: default_sample_rows_limit(),
            domain_instructions: default_domain_instructions(),
            custom_prompts: Vec::new(),
        }
    }
}

impl ServerConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let p = path.as_ref();
        let raw = fs::read_to_string(p)
            .with_context(|| format!("Failed to read config file at {}", p.display()))?;
        let cfg: Self = serde_json::from_str(&raw)
            .with_context(|| format!("Failed to parse JSON config at {}", p.display()))?;
        Ok(cfg)
    }

    pub fn load_or_default(path: impl AsRef<Path>) -> Result<Self> {
        let p = path.as_ref();
        if p.exists() {
            Self::from_file(p)
        } else {
            warn!(path = %p.display(), "Config file not found, using built-in defaults");
            Ok(Self::default())
        }
    }
}

// ============================================================================
// 2. Database Model & Schema Introspection
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnModel {
    pub cid: i64,
    pub name: String,
    pub data_type: String,
    pub not_null: bool,
    pub default_value: Option<String>,
    pub primary_key: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForeignKeyModel {
    pub id: i64,
    pub seq: i64,
    pub target_table: String,
    pub from_column: String,
    pub to_column: String,
    pub on_update: String,
    pub on_delete: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableModel {
    pub name: String,
    pub row_count: i64,
    pub columns: Vec<ColumnModel>,
    pub foreign_keys: Vec<ForeignKeyModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseModel {
    pub database_path: String,
    pub table_count: usize,
    pub tables: Vec<TableModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfoResponse {
    pub server_name: String,
    pub server_version: String,
    pub database_path: String,
    pub allow_write: bool,
    pub table_count: usize,
    pub capabilities: Vec<String>,
}

fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

pub fn introspect_database_model(conn: &Connection, db_path: &Path) -> Result<DatabaseModel> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
         ORDER BY name ASC",
    )?;
    let table_names: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut tables = Vec::with_capacity(table_names.len());
    for table_name in table_names {
        let quoted = quote_ident(&table_name);

        let count_sql = format!("SELECT COUNT(*) FROM {quoted}");
        let row_count: i64 = conn.query_row(&count_sql, [], |r| r.get(0))?;

        let pragma_cols = format!("PRAGMA table_info({quoted})");
        let mut col_stmt = conn.prepare(&pragma_cols)?;
        let columns: Vec<ColumnModel> = col_stmt
            .query_map([], |row| {
                Ok(ColumnModel {
                    cid: row.get(0)?,
                    name: row.get(1)?,
                    data_type: row.get(2)?,
                    not_null: row.get::<_, i64>(3)? != 0,
                    default_value: row.get(4)?,
                    primary_key: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let pragma_fks = format!("PRAGMA foreign_key_list({quoted})");
        let mut fk_stmt = conn.prepare(&pragma_fks)?;
        let foreign_keys: Vec<ForeignKeyModel> = fk_stmt
            .query_map([], |row| {
                Ok(ForeignKeyModel {
                    id: row.get(0)?,
                    seq: row.get(1)?,
                    target_table: row.get(2)?,
                    from_column: row.get(3)?,
                    to_column: row.get(4)?,
                    on_update: row.get(5)?,
                    on_delete: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        tables.push(TableModel {
            name: table_name,
            row_count,
            columns,
            foreign_keys,
        });
    }

    Ok(DatabaseModel {
        database_path: db_path.display().to_string(),
        table_count: tables.len(),
        tables,
    })
}

// ============================================================================
// 3. Resources
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceDescriptor {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReadResourceRequest {
    pub uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResourceResponse {
    pub uri: String,
    pub mime_type: String,
    pub content: JsonValue,
}

// ============================================================================
// 4. Prompts
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptDescriptor {
    pub name: String,
    pub description: String,
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GetPromptRequest {
    pub name: String,
    #[serde(default)]
    pub arguments: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetPromptResponse {
    pub name: String,
    pub description: String,
    pub messages: Vec<PromptMessage>,
}

// ============================================================================
// 5. Tools (read_query, write_query, paginated_query)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub mutating: bool,
    pub enabled: bool,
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

// ============================================================================
// SQL Helpers & Guardrails
// ============================================================================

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
        anyhow::bail!("Multiple SQL statements are not allowed in read-only queries");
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
        anyhow::bail!("Only SELECT or WITH read-only statements are allowed");
    }

    const FORBIDDEN: &[&str] = &[
        "INSERT", "UPDATE", "DELETE", "DROP", "ALTER", "CREATE", "REPLACE", "ATTACH",
        "DETACH", "VACUUM", "REINDEX", "PRAGMA", "BEGIN", "COMMIT", "ROLLBACK", "SAVEPOINT",
    ];

    for kw in FORBIDDEN {
        if contains_forbidden_keyword(&upper, kw) {
            anyhow::bail!("Forbidden SQL keyword '{kw}' in read-only query");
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

pub fn open_sqlite_conn(db_path: &Path, allow_write: bool) -> Result<Connection> {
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

fn collect_rows(stmt: &mut rusqlite::Statement<'_>, limit: usize) -> Result<(Vec<String>, Vec<JsonValue>, bool)> {
    let columns: Vec<String> = stmt.column_names().map(ToString::to_string).collect();
    let mut rows_out: Vec<JsonValue> = Vec::with_capacity(limit.min(256));
    let mut has_more = false;

    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if rows_out.len() == limit {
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

    Ok((columns, rows_out, has_more))
}

// ============================================================================
// 6. Universal MCP Store
// ============================================================================

#[derive(Clone)]
pub struct UniversalSqliteMcpStore {
    config: Arc<ServerConfig>,
    db_path: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl UniversalSqliteMcpStore {
    pub fn from_config(config: ServerConfig) -> Result<Self> {
        let db_path = PathBuf::from(&config.db_path);
        let conn = open_sqlite_conn(&db_path, config.allow_write)?;
        info!(
            server = %config.server_name,
            db_path = %db_path.display(),
            allow_write = config.allow_write,
            "Initialized Universal SQLite MCP Store"
        );
        Ok(Self {
            config: Arc::new(config),
            db_path,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    pub async fn server_info(&self) -> Result<ServerInfoResponse> {
        let model = self.database_model().await?;
        Ok(ServerInfoResponse {
            server_name: self.config.server_name.clone(),
            server_version: self.config.server_version.clone(),
            database_path: model.database_path,
            allow_write: self.config.allow_write,
            table_count: model.table_count,
            capabilities: vec![
                "database_model".to_string(),
                "resources".to_string(),
                "prompts".to_string(),
                "tools".to_string(),
            ],
        })
    }

    pub async fn database_model(&self) -> Result<DatabaseModel> {
        let conn_arc = Arc::clone(&self.conn);
        let db_path = self.db_path.clone();
        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            introspect_database_model(&conn, &db_path)
        })
        .await?
    }

    // --- Resources ---

    pub async fn list_resources(&self) -> Result<Vec<ResourceDescriptor>> {
        let model = self.database_model().await?;
        let mut resources = vec![
            ResourceDescriptor {
                uri: "sqlite://schema".to_string(),
                name: "Full Database Schema".to_string(),
                description: "Complete relational schema with columns, primary keys, foreign keys, and row counts.".to_string(),
                mime_type: "application/json".to_string(),
            },
            ResourceDescriptor {
                uri: "sqlite://tables".to_string(),
                name: "Table Inventory".to_string(),
                description: "List of all user tables and their row counts.".to_string(),
                mime_type: "application/json".to_string(),
            },
        ];

        for t in &model.tables {
            resources.push(ResourceDescriptor {
                uri: format!("sqlite://table/{}/schema", t.name),
                name: format!("Table '{}' Schema", t.name),
                description: format!("Column definitions and foreign keys for table '{}'.", t.name),
                mime_type: "application/json".to_string(),
            });
            resources.push(ResourceDescriptor {
                uri: format!("sqlite://table/{}/sample", t.name),
                name: format!("Table '{}' Sample Rows", t.name),
                description: format!(
                    "Up to {} sample rows from table '{}'.",
                    self.config.sample_rows_limit, t.name
                ),
                mime_type: "application/json".to_string(),
            });
        }

        Ok(resources)
    }

    pub async fn read_resource(&self, uri: &str) -> Result<ReadResourceResponse> {
        let model = self.database_model().await?;

        if uri == "sqlite://schema" {
            return Ok(ReadResourceResponse {
                uri: uri.to_string(),
                mime_type: "application/json".to_string(),
                content: serde_json::to_value(&model)?,
            });
        }

        if uri == "sqlite://tables" {
            let summary: Vec<JsonValue> = model
                .tables
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "name": t.name,
                        "row_count": t.row_count,
                        "column_count": t.columns.len(),
                        "foreign_key_count": t.foreign_keys.len(),
                    })
                })
                .collect();
            return Ok(ReadResourceResponse {
                uri: uri.to_string(),
                mime_type: "application/json".to_string(),
                content: JsonValue::Array(summary),
            });
        }

        if let Some(rest) = uri.strip_prefix("sqlite://table/") {
            if let Some(table_name) = rest.strip_suffix("/schema") {
                let table = model
                    .tables
                    .into_iter()
                    .find(|t| t.name == table_name)
                    .with_context(|| format!("Unknown table '{table_name}'"))?;
                return Ok(ReadResourceResponse {
                    uri: uri.to_string(),
                    mime_type: "application/json".to_string(),
                    content: serde_json::to_value(table)?,
                });
            }

            if let Some(table_name) = rest.strip_suffix("/sample") {
                let exists = model.tables.iter().any(|t| t.name == table_name);
                if !exists {
                    anyhow::bail!("Unknown table '{table_name}'");
                }
                let sample_limit = self.config.sample_rows_limit.max(1);
                let sql = format!("SELECT * FROM {} LIMIT {}", quote_ident(table_name), sample_limit);
                let query_res = self.read_query(sql, Some(sample_limit)).await?;
                return Ok(ReadResourceResponse {
                    uri: uri.to_string(),
                    mime_type: "application/json".to_string(),
                    content: serde_json::json!({
                        "table": table_name,
                        "sample_limit": sample_limit,
                        "rows": query_res.rows,
                    }),
                });
            }
        }

        anyhow::bail!("Unsupported resource URI '{uri}'")
    }

    // --- Prompts ---

    pub fn list_prompts(&self) -> Vec<PromptDescriptor> {
        let mut prompts = vec![
            PromptDescriptor {
                name: "explore_database".to_string(),
                description: "System prompt with full schema summary and safety rules for exploring the SQLite database.".to_string(),
                arguments: vec![],
            },
            PromptDescriptor {
                name: "write_sql_query".to_string(),
                description: "Generate a safe SQLite query for a natural-language question using schema relationships.".to_string(),
                arguments: vec!["question".to_string()],
            },
            PromptDescriptor {
                name: "analyze_table".to_string(),
                description: "Inspect a specific table's columns, foreign keys, and summary statistics.".to_string(),
                arguments: vec!["table_name".to_string()],
            },
            PromptDescriptor {
                name: "paginate_large_table".to_string(),
                description: "Guide an agent to iterate over a large table safely using paginated_query.".to_string(),
                arguments: vec!["table_name".to_string(), "page_size".to_string()],
            },
        ];

        for cp in &self.config.custom_prompts {
            prompts.push(PromptDescriptor {
                name: cp.name.clone(),
                description: cp.description.clone(),
                arguments: cp.arguments.clone(),
            });
        }

        prompts
    }

    pub async fn get_prompt(&self, req: GetPromptRequest) -> Result<GetPromptResponse> {
        let model = self.database_model().await?;
        let schema_overview: String = model
            .tables
            .iter()
            .map(|t| {
                let cols: Vec<String> = t
                    .columns
                    .iter()
                    .map(|c| format!("{}:{}", c.name, c.data_type))
                    .collect();
                format!("- {} ({} rows): {}", t.name, t.row_count, cols.join(", "))
            })
            .collect::<Vec<_>>()
            .join("\n");

        match req.name.as_str() {
            "explore_database" => Ok(GetPromptResponse {
                name: req.name,
                description: "Database exploration instructions with live schema context.".to_string(),
                messages: vec![
                    PromptMessage {
                        role: "system".to_string(),
                        content: format!(
                            "{}\n\nDatabase: {} ({} tables)\nWrite mode enabled: {}\n\nSchema overview:\n{}",
                            self.config.domain_instructions,
                            model.database_path,
                            model.table_count,
                            self.config.allow_write,
                            schema_overview
                        ),
                    },
                    PromptMessage {
                        role: "user".to_string(),
                        content: "Summarize the key entities in this SQLite database and suggest 3 insightful analytical queries.".to_string(),
                    },
                ],
            }),
            "write_sql_query" => {
                let question = req
                    .arguments
                    .get("question")
                    .cloned()
                    .unwrap_or_else(|| "Show top 10 records".to_string());
                Ok(GetPromptResponse {
                    name: req.name,
                    description: "Schema-aware SQL generation prompt.".to_string(),
                    messages: vec![
                        PromptMessage {
                            role: "system".to_string(),
                            content: format!(
                                "{}\n\nUse only valid SQLite syntax and existing tables/columns:\n{}",
                                self.config.domain_instructions, schema_overview
                            ),
                        },
                        PromptMessage {
                            role: "user".to_string(),
                            content: format!("Write a SQLite query to answer: {question}"),
                        },
                    ],
                })
            }
            "analyze_table" => {
                let table_name = req
                    .arguments
                    .get("table_name")
                    .context("Missing required prompt argument 'table_name'")?;
                let table = model
                    .tables
                    .iter()
                    .find(|t| &t.name == table_name)
                    .with_context(|| format!("Unknown table '{table_name}'"))?;
                Ok(GetPromptResponse {
                    name: req.name,
                    description: format!("Table analysis prompt for '{table_name}'."),
                    messages: vec![
                        PromptMessage {
                            role: "system".to_string(),
                            content: self.config.domain_instructions.clone(),
                        },
                        PromptMessage {
                            role: "user".to_string(),
                            content: format!(
                                "Analyze table '{}' ({} rows). Metadata:\n{}",
                                table.name,
                                table.row_count,
                                serde_json::to_string_pretty(table)?
                            ),
                        },
                    ],
                })
            }
            "paginate_large_table" => {
                let table_name = req
                    .arguments
                    .get("table_name")
                    .cloned()
                    .unwrap_or_else(|| "lap_times".to_string());
                let page_size = req
                    .arguments
                    .get("page_size")
                    .cloned()
                    .unwrap_or_else(|| self.config.default_page_size.to_string());
                Ok(GetPromptResponse {
                    name: req.name,
                    description: "Paginated traversal prompt.".to_string(),
                    messages: vec![
                        PromptMessage {
                            role: "system".to_string(),
                            content: self.config.domain_instructions.clone(),
                        },
                        PromptMessage {
                            role: "user".to_string(),
                            content: format!(
                                "Fetch data from '{table_name}' using tool 'paginated_query' with page=1, page_size={page_size}, and an explicit ORDER BY clause. Continue while has_more is true."
                            ),
                        },
                    ],
                })
            }
            custom_name => {
                let cp = self
                    .config
                    .custom_prompts
                    .iter()
                    .find(|p| p.name == custom_name)
                    .with_context(|| format!("Unknown prompt '{custom_name}'"))?;
                let mut rendered = cp.template.clone();
                for (k, v) in &req.arguments {
                    rendered = rendered.replace(&format!("{{{{{k}}}}}"), v);
                }
                Ok(GetPromptResponse {
                    name: cp.name.clone(),
                    description: cp.description.clone(),
                    messages: vec![
                        PromptMessage {
                            role: "system".to_string(),
                            content: format!(
                                "{}\n\nSchema overview:\n{}",
                                self.config.domain_instructions, schema_overview
                            ),
                        },
                        PromptMessage {
                            role: "user".to_string(),
                            content: rendered,
                        },
                    ],
                })
            }
        }
    }

    // --- Tools ---

    pub fn list_tools(&self) -> Vec<ToolDescriptor> {
        vec![
            ToolDescriptor {
                name: "read_query".to_string(),
                description: format!(
                    "Execute a safe read-only SELECT or WITH query (default_max_rows={}, hard_max_rows={}).",
                    self.config.default_max_rows, self.config.hard_max_rows
                ),
                mutating: false,
                enabled: true,
            },
            ToolDescriptor {
                name: "paginated_query".to_string(),
                description: format!(
                    "Execute a read-only SELECT or WITH query with page/page_size pagination (default_page_size={}, max_page_size={}).",
                    self.config.default_page_size, self.config.max_page_size
                ),
                mutating: false,
                enabled: true,
            },
            ToolDescriptor {
                name: "write_query".to_string(),
                description: "Execute a single INSERT, UPDATE, or DELETE statement when allow_write=true in config.json.".to_string(),
                mutating: true,
                enabled: self.config.allow_write,
            },
        ]
    }

    pub async fn read_query(
        &self,
        sql: String,
        max_rows: Option<usize>,
    ) -> Result<ReadQueryResponse> {
        let clean_sql = validate_read_only_sql(&sql)?;
        let default_max = self.config.default_max_rows.max(1);
        let hard_max = self.config.hard_max_rows.max(default_max);
        let limit = max_rows.unwrap_or(default_max).clamp(1, hard_max);

        let conn_arc = Arc::clone(&self.conn);
        debug!(limit, "Executing read_query");
        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            let start = Instant::now();
            let wrapped_sql = format!("SELECT * FROM ({clean_sql}) AS _q LIMIT {}", limit + 1);
            let mut stmt = conn.prepare(&wrapped_sql)?;
            let (columns, rows, truncated) = collect_rows(&mut stmt, limit)?;
            let row_count = rows.len();
            Ok(ReadQueryResponse {
                columns,
                row_count,
                truncated,
                duration_ms: start.elapsed().as_millis(),
                rows,
            })
        })
        .await?
    }

    pub async fn paginated_query(
        &self,
        sql: String,
        page: Option<usize>,
        page_size: Option<usize>,
    ) -> Result<PaginatedQueryResponse> {
        let clean_sql = validate_read_only_sql(&sql)?;
        let page_num = page.unwrap_or(1).max(1);
        let default_ps = self.config.default_page_size.max(1);
        let max_ps = self.config.max_page_size.max(default_ps);
        let size = page_size.unwrap_or(default_ps).clamp(1, max_ps);
        let offset = (page_num - 1).saturating_mul(size);

        let conn_arc = Arc::clone(&self.conn);
        debug!(page = page_num, page_size = size, offset, "Executing paginated_query");
        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            let start = Instant::now();
            let wrapped_sql = format!(
                "SELECT * FROM ({clean_sql}) AS _paged LIMIT {} OFFSET {}",
                size + 1,
                offset
            );
            let mut stmt = conn.prepare(&wrapped_sql)?;
            let (columns, rows, has_more) = collect_rows(&mut stmt, size)?;
            let row_count = rows.len();
            let next_page = if has_more { Some(page_num + 1) } else { None };
            Ok(PaginatedQueryResponse {
                columns,
                page: page_num,
                page_size: size,
                offset,
                row_count,
                has_more,
                next_page,
                duration_ms: start.elapsed().as_millis(),
                rows,
            })
        })
        .await?
    }

    pub async fn write_query(&self, sql: String) -> Result<WriteQueryResponse> {
        if !self.config.allow_write {
            anyhow::bail!("write_query is disabled in config.json (allow_write=false)");
        }
        let clean_sql = validate_write_sql(&sql)?;
        let conn_arc = Arc::clone(&self.conn);
        warn!("Executing write_query");
        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            let start = Instant::now();
            let rows_affected = conn.execute(&clean_sql, [])?;
            let last_insert_rowid = conn.last_insert_rowid();
            Ok(WriteQueryResponse {
                rows_affected,
                last_insert_rowid,
                duration_ms: start.elapsed().as_millis(),
            })
        })
        .await?
    }

    pub async fn call_tool(&self, req: CallToolRequest) -> CallToolResponse {
        match req.name.as_str() {
            "read_query" => match serde_json::from_value::<ReadQueryRequest>(req.arguments) {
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
                    result: serde_json::json!({ "error": format!("Invalid arguments: {err}") }),
                },
            },
            "paginated_query" => match serde_json::from_value::<PaginatedQueryRequest>(req.arguments) {
                Ok(args) => match self.paginated_query(args.sql, args.page, args.page_size).await {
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
                    result: serde_json::json!({ "error": format!("Invalid arguments: {err}") }),
                },
            },
            "write_query" => match serde_json::from_value::<WriteQueryRequest>(req.arguments) {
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
                    result: serde_json::json!({ "error": format!("Invalid arguments: {err}") }),
                },
            },
            other => CallToolResponse {
                tool: other.to_string(),
                is_error: true,
                result: serde_json::json!({ "error": format!("Unknown tool '{other}'") }),
            },
        }
    }
}

// ============================================================================
// 7. Axum HTTP Handlers & Router
// ============================================================================

fn error_response(err: anyhow::Error) -> axum::response::Response {
    let msg = err.to_string();
    let status = if msg.contains("disabled")
        || msg.contains("Forbidden")
        || msg.contains("only allows")
        || msg.contains("Only SELECT")
        || msg.contains("Multiple SQL")
        || msg.contains("Unknown")
        || msg.contains("Unsupported")
        || msg.contains("Missing required")
        || msg.contains("cannot be empty")
    {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, Json(ErrorResponse { error: msg })).into_response()
}

async fn handle_info(State(store): State<UniversalSqliteMcpStore>) -> impl IntoResponse {
    match store.server_info().await {
        Ok(info) => (StatusCode::OK, Json(info)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_schema(State(store): State<UniversalSqliteMcpStore>) -> impl IntoResponse {
    match store.database_model().await {
        Ok(model) => (StatusCode::OK, Json(model)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_list_resources(State(store): State<UniversalSqliteMcpStore>) -> impl IntoResponse {
    match store.list_resources().await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_read_resource(
    State(store): State<UniversalSqliteMcpStore>,
    Json(req): Json<ReadResourceRequest>,
) -> impl IntoResponse {
    match store.read_resource(&req.uri).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_list_prompts(State(store): State<UniversalSqliteMcpStore>) -> impl IntoResponse {
    (StatusCode::OK, Json(store.list_prompts()))
}

async fn handle_get_prompt(
    State(store): State<UniversalSqliteMcpStore>,
    Json(req): Json<GetPromptRequest>,
) -> impl IntoResponse {
    match store.get_prompt(req).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_list_tools(State(store): State<UniversalSqliteMcpStore>) -> impl IntoResponse {
    (StatusCode::OK, Json(store.list_tools()))
}

async fn handle_read_query(
    State(store): State<UniversalSqliteMcpStore>,
    Json(req): Json<ReadQueryRequest>,
) -> impl IntoResponse {
    match store.read_query(req.sql, req.max_rows).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_paginated_query(
    State(store): State<UniversalSqliteMcpStore>,
    Json(req): Json<PaginatedQueryRequest>,
) -> impl IntoResponse {
    match store.paginated_query(req.sql, req.page, req.page_size).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_write_query(
    State(store): State<UniversalSqliteMcpStore>,
    Json(req): Json<WriteQueryRequest>,
) -> impl IntoResponse {
    match store.write_query(req.sql).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_call_tool(
    State(store): State<UniversalSqliteMcpStore>,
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

pub fn build_router(store: UniversalSqliteMcpStore) -> Router {
    Router::new()
        .route("/info", get(handle_info))
        .route("/schema", get(handle_schema))
        .route("/resources", get(handle_list_resources))
        .route("/resources/read", post(handle_read_resource))
        .route("/prompts", get(handle_list_prompts))
        .route("/prompts/get", post(handle_get_prompt))
        .route("/tools", get(handle_list_tools))
        .route("/tools/call", post(handle_call_tool))
        .route("/tools/read_query", post(handle_read_query))
        .route("/tools/paginated_query", post(handle_paginated_query))
        .route("/tools/write_query", post(handle_write_query))
        .with_state(store)
}

pub async fn run_server(store: UniversalSqliteMcpStore) -> Result<()> {
    let addr: SocketAddr = store
        .config()
        .bind_addr
        .parse()
        .with_context(|| format!("Invalid bind_addr '{}'", store.config().bind_addr))?;
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind Universal MCP server to {addr}"))?;
    info!(
        server = %store.config().server_name,
        %addr,
        "Universal SQLite MCP server listening"
    );
    axum::serve(listener, build_router(store)).await?;
    Ok(())
}