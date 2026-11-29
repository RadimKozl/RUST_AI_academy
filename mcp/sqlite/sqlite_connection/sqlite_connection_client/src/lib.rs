use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};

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

#[derive(Clone)]
pub struct SqliteConnectionClient {
    base_url: String,
    http: Client,
}

impl SqliteConnectionClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: Client::new(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn health(&self) -> Result<HealthResponse> {
        let url = format!("{}/health", self.base_url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed calling {url}"))?
            .error_for_status()?;
        resp.json::<HealthResponse>().await.context("Invalid health JSON")
    }

    pub async fn get_schema(&self) -> Result<DatabaseSchema> {
        let url = format!("{}/schema", self.base_url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed calling {url}"))?
            .error_for_status()?;
        resp.json::<DatabaseSchema>().await.context("Invalid schema JSON")
    }

    pub async fn get_table(&self, table_name: &str) -> Result<TableSchema> {
        let url = format!("{}/tables/{table_name}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed calling {url}"))?
            .error_for_status()?;
        resp.json::<TableSchema>().await.context("Invalid table JSON")
    }
}