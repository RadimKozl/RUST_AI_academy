use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value as JsonValue};
use tokio::net::TcpListener;
use tracing::{debug, info};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnMeta {
    pub cid: i32,
    pub name: String,
    #[serde(rename = "type")]
    pub col_type: String,
    pub not_null: bool,
    pub primary_key: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForeignKeyMeta {
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableSchemaResource {
    pub name: String,
    pub row_count: i64,
    pub columns: Vec<ColumnMeta>,
    pub foreign_keys: Vec<ForeignKeyMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseSchemaResource {
    pub db_path: String,
    pub read_only: bool,
    pub table_count: usize,
    pub tables: Vec<TableSchemaResource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleRowsResource {
    pub table: String,
    pub limit: usize,
    pub row_count: usize,
    pub rows: Vec<Map<String, JsonValue>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceDescriptor {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
    pub is_template: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResourceResponse {
    pub uri: String,
    pub mime_type: String,
    pub contents: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ErrorResponse {
    error: String,
}

fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

pub fn open_sqlite_readonly(db_path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Failed to open SQLite database at {}", db_path.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch("PRAGMA query_only = ON; PRAGMA foreign_keys = ON;")?;
    Ok(conn)
}

pub fn list_table_names(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT name
         FROM sqlite_master
         WHERE type = 'table'
           AND name NOT LIKE 'sqlite_%'
         ORDER BY name ASC",
    )?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut names = Vec::new();
    for r in rows {
        names.push(r?);
    }
    Ok(names)
}

pub fn load_table_schema_resource(conn: &Connection, table_name: &str) -> Result<TableSchemaResource> {
    let valid_tables = list_table_names(conn)?;
    if !valid_tables.iter().any(|t| t == table_name) {
        anyhow::bail!("Table '{table_name}' not found");
    }

    let quoted = quote_ident(table_name);
    let row_count: i64 =
        conn.query_row(&format!("SELECT COUNT(*) FROM {quoted}"), [], |r| r.get(0))?;

    let mut columns: Vec<ColumnMeta> = Vec::new();
    {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({quoted})"))?;
        let rows = stmt.query_map([], |row| {
            Ok(ColumnMeta {
                cid: row.get(0)?,
                name: row.get(1)?,
                col_type: row.get(2)?,
                not_null: row.get::<_, i32>(3)? != 0,
                primary_key: row.get(5)?,
            })
        })?;
        for c in rows {
            columns.push(c?);
        }
    }

    let mut foreign_keys: Vec<ForeignKeyMeta> = Vec::new();
    {
        let mut stmt = conn.prepare(&format!("PRAGMA foreign_key_list({quoted})"))?;
        let rows = stmt.query_map([], |row| {
            Ok(ForeignKeyMeta {
                to_table: row.get(2)?,
                from_column: row.get(3)?,
                to_column: row.get(4)?,
            })
        })?;
        for fk in rows {
            foreign_keys.push(fk?);
        }
    }

    Ok(TableSchemaResource {
        name: table_name.to_string(),
        row_count,
        columns,
        foreign_keys,
    })
}

pub fn load_database_schema_resource(
    conn: &Connection,
    db_path: &Path,
) -> Result<DatabaseSchemaResource> {
    let table_names = list_table_names(conn)?;
    let mut tables = Vec::with_capacity(table_names.len());
    for name in &table_names {
        tables.push(load_table_schema_resource(conn, name)?);
    }
    let table_count = tables.len();
    Ok(DatabaseSchemaResource {
        db_path: db_path.display().to_string(),
        read_only: true,
        table_count,
        tables,
    })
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

pub fn load_sample_rows_resource(
    conn: &Connection,
    table_name: &str,
    limit: usize,
) -> Result<SampleRowsResource> {
    let valid_tables = list_table_names(conn)?;
    if !valid_tables.iter().any(|t| t == table_name) {
        anyhow::bail!("Table '{table_name}' not found");
    }

    let safe_limit = limit.clamp(1, 50);
    let quoted = quote_ident(table_name);
    let sql = format!("SELECT * FROM {quoted} LIMIT {safe_limit}");
    let mut stmt = conn.prepare(&sql)?;

    let col_names: Vec<String> = stmt.column_names().map(ToString::to_string).collect();

    let mut rows_out: Vec<Map<String, JsonValue>> = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let mut obj = Map::new();
        for (idx, col_name) in col_names.iter().enumerate() {
            let v = row.get_ref(idx)?;
            obj.insert(col_name.clone(), sql_value_to_json(v));
        }
        rows_out.push(obj);
    }

    let row_count = rows_out.len();
    Ok(SampleRowsResource {
        table: table_name.to_string(),
        limit: safe_limit,
        row_count,
        rows: rows_out,
    })
}

pub fn available_resources() -> Vec<ResourceDescriptor> {
    vec![
        ResourceDescriptor {
            uri: "sqlite://schema".to_string(),
            name: "Database Schema".to_string(),
            description: "Full schema across all tables including columns, primary keys, foreign keys, and row counts.".to_string(),
            mime_type: "application/json".to_string(),
            is_template: false,
        },
        ResourceDescriptor {
            uri: "sqlite://tables".to_string(),
            name: "Tables Overview".to_string(),
            description: "List of all SQLite tables with row counts and foreign key counts.".to_string(),
            mime_type: "application/json".to_string(),
            is_template: false,
        },
        ResourceDescriptor {
            uri: "sqlite://tables/{name}/schema".to_string(),
            name: "Table Schema".to_string(),
            description: "Schema metadata for a single table (e.g. sqlite://tables/results/schema).".to_string(),
            mime_type: "application/json".to_string(),
            is_template: true,
        },
        ResourceDescriptor {
            uri: "sqlite://tables/{name}/sample".to_string(),
            name: "Table Sample Rows".to_string(),
            description: "Sample rows for a table (e.g. sqlite://tables/lap_times/sample?limit=5).".to_string(),
            mime_type: "application/json".to_string(),
            is_template: true,
        },
    ]
}

fn parse_query_params(raw_query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in raw_query.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(k.to_string(), v.replace("%20", " "));
        }
    }
    map
}

pub fn read_resource_by_uri(
    conn: &Connection,
    db_path: &Path,
    uri: &str,
) -> Result<ReadResourceResponse> {
    let (base_uri, raw_query) = uri.split_once('?').unwrap_or((uri, ""));
    let params = parse_query_params(raw_query);

    if base_uri == "sqlite://schema" {
        let schema = load_database_schema_resource(conn, db_path)?;
        return Ok(ReadResourceResponse {
            uri: uri.to_string(),
            mime_type: "application/json".to_string(),
            contents: serde_json::to_value(schema)?,
        });
    }

    if base_uri == "sqlite://tables" {
        let schema = load_database_schema_resource(conn, db_path)?;
        let overview: Vec<BTreeMap<String, JsonValue>> = schema
            .tables
            .into_iter()
            .map(|t| {
                let mut m = BTreeMap::new();
                m.insert("name".to_string(), JsonValue::String(t.name));
                m.insert("row_count".to_string(), JsonValue::Number(Number::from(t.row_count)));
                m.insert(
                    "column_count".to_string(),
                    JsonValue::Number(Number::from(t.columns.len() as u64)),
                );
                m.insert(
                    "foreign_key_count".to_string(),
                    JsonValue::Number(Number::from(t.foreign_keys.len() as u64)),
                );
                m
            })
            .collect();
        return Ok(ReadResourceResponse {
            uri: uri.to_string(),
            mime_type: "application/json".to_string(),
            contents: serde_json::to_value(overview)?,
        });
    }

    if let Some(rest) = base_uri.strip_prefix("sqlite://tables/") {
        if let Some(table_name) = rest.strip_suffix("/schema") {
            let table_schema = load_table_schema_resource(conn, table_name)?;
            return Ok(ReadResourceResponse {
                uri: uri.to_string(),
                mime_type: "application/json".to_string(),
                contents: serde_json::to_value(table_schema)?,
            });
        }
        if let Some(table_name) = rest.strip_suffix("/sample") {
            let limit = params
                .get("limit")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(5);
            let sample = load_sample_rows_resource(conn, table_name, limit)?;
            return Ok(ReadResourceResponse {
                uri: uri.to_string(),
                mime_type: "application/json".to_string(),
                contents: serde_json::to_value(sample)?,
            });
        }
    }

    anyhow::bail!("Unsupported or unknown resource URI '{uri}'")
}

#[derive(Clone)]
pub struct SqliteResourceStore {
    db_path: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl SqliteResourceStore {
    pub fn new(db_path: impl AsRef<Path>) -> Result<Self> {
        let path_buf = db_path.as_ref().to_path_buf();
        let conn = open_sqlite_readonly(&path_buf)?;
        info!(path = %path_buf.display(), "Opened read-only SQLite store for resources");
        Ok(Self {
            db_path: path_buf,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub async fn read_uri(&self, uri: &str) -> Result<ReadResourceResponse> {
        let conn_arc = Arc::clone(&self.conn);
        let db_path = self.db_path.clone();
        let uri_owned = uri.to_string();
        debug!(uri = %uri_owned, "Reading SQLite resource");
        tokio::task::spawn_blocking(move || {
            let conn = conn_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("SQLite connection mutex poisoned"))?;
            read_resource_by_uri(&conn, &db_path, &uri_owned)
        })
        .await?
    }
}

#[derive(Debug, Deserialize)]
struct ReadQueryParams {
    uri: String,
}

#[derive(Debug, Deserialize)]
struct SampleQueryParams {
    limit: Option<usize>,
}

fn error_response(err: anyhow::Error) -> axum::response::Response {
    let msg = err.to_string();
    let status = if msg.contains("not found") || msg.contains("Unsupported or unknown resource") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, Json(ErrorResponse { error: msg })).into_response()
}

async fn handle_list_resources() -> impl IntoResponse {
    (StatusCode::OK, Json(available_resources()))
}

async fn handle_read_resource_uri(
    State(store): State<SqliteResourceStore>,
    Query(q): Query<ReadQueryParams>,
) -> impl IntoResponse {
    match store.read_uri(&q.uri).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_db_schema(State(store): State<SqliteResourceStore>) -> impl IntoResponse {
    match store.read_uri("sqlite://schema").await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_tables_overview(State(store): State<SqliteResourceStore>) -> impl IntoResponse {
    match store.read_uri("sqlite://tables").await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_table_schema(
    State(store): State<SqliteResourceStore>,
    AxumPath(name): AxumPath<String>,
) -> impl IntoResponse {
    let uri = format!("sqlite://tables/{name}/schema");
    match store.read_uri(&uri).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_table_sample(
    State(store): State<SqliteResourceStore>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<SampleQueryParams>,
) -> impl IntoResponse {
    let limit = q.limit.unwrap_or(5);
    let uri = format!("sqlite://tables/{name}/sample?limit={limit}");
    match store.read_uri(&uri).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

pub fn build_router(store: SqliteResourceStore) -> Router {
    Router::new()
        .route("/resources", get(handle_list_resources))
        .route("/resources/read", get(handle_read_resource_uri))
        .route("/resources/schema", get(handle_db_schema))
        .route("/resources/tables", get(handle_tables_overview))
        .route("/resources/tables/{name}/schema", get(handle_table_schema))
        .route("/resources/tables/{name}/sample", get(handle_table_sample))
        .with_state(store)
}

pub async fn run_server(store: SqliteResourceStore, addr: SocketAddr) -> Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind resource server to {addr}"))?;
    info!(%addr, "SQLite resource server listening");
    axum::serve(listener, build_router(store)).await?;
    Ok(())
}