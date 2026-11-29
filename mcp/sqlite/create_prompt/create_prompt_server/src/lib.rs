use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

const SYSTEM_INSTRUCTIONS: &str = "system_instructions";
const ANALYZE_SCHEMA: &str = "analyze_database_schema";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptDescriptor {
    pub name: String,
    pub title: String,
    pub description: String,
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedPrompt {
    pub name: String,
    pub arguments: BTreeMap<String, String>,
    pub prompt: String,
}

#[derive(Debug, Deserialize)]
struct RenderPromptRequest {
    name: String,
    #[serde(default)]
    arguments: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct TableSummary {
    pub name: String,
    /// One line per column: name, declared type and constraints.
    pub columns: Vec<String>,
    /// Formatted as `column -> table.column`.
    pub foreign_keys: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SchemaSummary {
    pub database: String,
    pub table_count: usize,
    pub tables: Vec<TableSummary>,
}

#[derive(Debug)]
pub enum PromptError {
    UnknownPrompt(String),
    UnknownTable(String),
}

impl std::fmt::Display for PromptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownPrompt(name) => write!(f, "Unknown prompt: {name}"),
            Self::UnknownTable(name) => write!(f, "Unknown table: {name}"),
        }
    }
}

impl std::error::Error for PromptError {}

pub fn open_sqlite_readonly(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Failed to open database {}", path.display()))
}

pub fn load_schema_summary(conn: &Connection, path: &Path) -> Result<SchemaSummary> {
    let names = conn
        .prepare(
            "SELECT name FROM sqlite_schema
             WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
             ORDER BY name",
        )?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut tables = Vec::with_capacity(names.len());
    for name in names {
        let key_columns: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE pk > 0",
            [&name],
            |row| row.get(0),
        )?;

        let columns = conn
            .prepare(r#"SELECT name, type, "notnull", pk FROM pragma_table_info(?1) ORDER BY cid"#)?
            .query_map([&name], |row| {
                let mut line = format!("{} {}", row.get::<_, String>(0)?, row.get::<_, String>(1)?);
                if row.get::<_, i64>(3)? > 0 {
                    line.push_str(if key_columns > 1 {
                        " (part of composite primary key)"
                    } else {
                        " PRIMARY KEY"
                    });
                }
                if row.get::<_, bool>(2)? {
                    line.push_str(" NOT NULL");
                }
                Ok(line)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let foreign_keys = conn
            .prepare(
                r#"SELECT "from", "table", "to" FROM pragma_foreign_key_list(?1)
                   ORDER BY id, seq"#,
            )?
            .query_map([&name], |row| {
                let from: String = row.get(0)?;
                let table: String = row.get(1)?;
                // "to" is NULL when the key references the parent's primary key implicitly.
                let to: Option<String> = row.get(2)?;
                Ok(match to {
                    Some(to) => format!("{from} -> {table}.{to}"),
                    None => format!("{from} -> {table} (primary key)"),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        tables.push(TableSummary {
            name,
            columns,
            foreign_keys,
        });
    }

    let database = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());

    Ok(SchemaSummary {
        database,
        table_count: tables.len(),
        tables,
    })
}

pub fn available_prompts() -> Vec<PromptDescriptor> {
    vec![
        PromptDescriptor {
            name: SYSTEM_INSTRUCTIONS.to_string(),
            title: "System instructions".to_string(),
            description: "Rules for an assistant querying the database".to_string(),
            arguments: Vec::new(),
        },
        PromptDescriptor {
            name: ANALYZE_SCHEMA.to_string(),
            title: "Analyze database schema".to_string(),
            description: "Schema overview with an optional table to focus on".to_string(),
            arguments: vec!["focus_table".to_string()],
        },
    ]
}

fn describe_table(table: &TableSummary) -> String {
    let mut out = format!("Table: {}\n", table.name);
    for column in &table.columns {
        out.push_str(&format!("  - {column}\n"));
    }
    for key in &table.foreign_keys {
        out.push_str(&format!("  FK: {key}\n"));
    }
    out
}

pub fn render_prompt(
    summary: &SchemaSummary,
    name: &str,
    arguments: &BTreeMap<String, String>,
) -> Result<RenderedPrompt, PromptError> {
    let prompt = match name {
        SYSTEM_INSTRUCTIONS => format!(
            "You are a data analyst working with the SQLite database '{}' ({} tables).\n\
             - Write only read-only SELECT queries.\n\
             - Use only tables and columns that exist in the schema.\n\
             - Join tables through their foreign keys.\n\
             - Add LIMIT when a result could be large.\n\
             - If the data cannot answer a question, say so.",
            summary.database, summary.table_count
        ),
        ANALYZE_SCHEMA => {
            let focus = match arguments.get("focus_table").map(|s| s.trim()) {
                Some(wanted) if !wanted.is_empty() => Some(
                    summary
                        .tables
                        .iter()
                        .find(|t| t.name.eq_ignore_ascii_case(wanted))
                        .ok_or_else(|| PromptError::UnknownTable(wanted.to_string()))?,
                ),
                _ => None,
            };

            let mut out = format!(
                "Analyze the schema of the SQLite database '{}' ({} tables). \
                 Explain what each table stores, how the tables relate, and \
                 which questions the data can answer.\n\n",
                summary.database, summary.table_count
            );
            for table in &summary.tables {
                out.push_str(&describe_table(table));
                out.push('\n');
            }
            if let Some(table) = focus {
                out.push_str(&format!(
                    "[FOCUS]\nPay special attention to the table '{}': its columns, \
                     relationships and useful queries.\n\n{}",
                    table.name,
                    describe_table(table)
                ));
            }
            out
        }
        other => return Err(PromptError::UnknownPrompt(other.to_string())),
    };

    Ok(RenderedPrompt {
        name: name.to_string(),
        arguments: arguments.clone(),
        prompt,
    })
}

#[derive(Debug, Clone)]
pub struct SqlitePromptStore {
    summary: Arc<SchemaSummary>,
}

impl SqlitePromptStore {
    /// Reads the schema once. Restart the server after changing the schema.
    pub fn new(path: &Path) -> Result<Self> {
        let conn = open_sqlite_readonly(path)?;
        let summary = load_schema_summary(&conn, path)
            .with_context(|| format!("Failed to read schema from {}", path.display()))?;
        Ok(Self {
            summary: Arc::new(summary),
        })
    }

    pub fn render(
        &self,
        name: &str,
        arguments: &BTreeMap<String, String>,
    ) -> Result<RenderedPrompt, PromptError> {
        render_prompt(&self.summary, name, arguments)
    }
}

type ApiResult = Result<Json<RenderedPrompt>, (StatusCode, String)>;

fn respond(result: Result<RenderedPrompt, PromptError>) -> ApiResult {
    result.map(Json).map_err(|err| {
        let status = match err {
            PromptError::UnknownPrompt(_) => StatusCode::NOT_FOUND,
            PromptError::UnknownTable(_) => StatusCode::BAD_REQUEST,
        };
        (status, err.to_string())
    })
}

async fn list_handler() -> Json<Vec<PromptDescriptor>> {
    Json(available_prompts())
}

async fn get_handler(
    State(store): State<SqlitePromptStore>,
    UrlPath(name): UrlPath<String>,
    Query(arguments): Query<BTreeMap<String, String>>,
) -> ApiResult {
    respond(store.render(&name, &arguments))
}

async fn render_handler(
    State(store): State<SqlitePromptStore>,
    Json(request): Json<RenderPromptRequest>,
) -> ApiResult {
    respond(store.render(&request.name, &request.arguments))
}

pub async fn run_server(store: SqlitePromptStore, addr: SocketAddr) -> Result<()> {
    let app = Router::new()
        .route("/prompts", get(list_handler))
        .route("/prompts/render", post(render_handler))
        .route("/prompts/{name}", get(get_handler))
        .with_state(store);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind {addr}"))?;
    tracing::info!("Prompt server listening on http://{addr}");
    axum::serve(listener, app).await.context("Server error")
}