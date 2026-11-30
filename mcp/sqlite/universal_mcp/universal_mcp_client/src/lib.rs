use std::collections::HashMap;

use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfoResponse {
    pub server_name: String,
    pub server_version: String,
    pub database_path: String,
    pub allow_write: bool,
    pub table_count: usize,
    pub capabilities: Vec<String>,
}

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
pub struct ResourceDescriptor {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResourceResponse {
    pub uri: String,
    pub mime_type: String,
    pub content: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptDescriptor {
    pub name: String,
    pub description: String,
    pub arguments: Vec<String>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub mutating: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadQueryResponse {
    pub columns: Vec<String>,
    pub row_count: usize,
    pub truncated: bool,
    pub duration_ms: u128,
    pub rows: Vec<JsonValue>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteQueryResponse {
    pub rows_affected: usize,
    pub last_insert_rowid: i64,
    pub duration_ms: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallToolResponse {
    pub tool: String,
    pub is_error: bool,
    pub result: JsonValue,
}

#[derive(Debug, Clone)]
pub struct UniversalSqliteMcpClient {
    base_url: String,
    http: Client,
}

impl UniversalSqliteMcpClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: Client::new(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn server_info(&self) -> Result<ServerInfoResponse> {
        let url = format!("{}/info", self.base_url);
        let resp = self.http.get(&url).send().await?.error_for_status()?;
        resp.json::<ServerInfoResponse>()
            .await
            .context("Invalid /info JSON")
    }

    pub async fn database_model(&self) -> Result<DatabaseModel> {
        let url = format!("{}/schema", self.base_url);
        let resp = self.http.get(&url).send().await?.error_for_status()?;
        resp.json::<DatabaseModel>()
            .await
            .context("Invalid /schema JSON")
    }

    pub async fn list_resources(&self) -> Result<Vec<ResourceDescriptor>> {
        let url = format!("{}/resources", self.base_url);
        let resp = self.http.get(&url).send().await?.error_for_status()?;
        resp.json::<Vec<ResourceDescriptor>>()
            .await
            .context("Invalid /resources JSON")
    }

    pub async fn read_resource(&self, uri: &str) -> Result<ReadResourceResponse> {
        let url = format!("{}/resources/read", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "uri": uri }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<ReadResourceResponse>()
            .await
            .context("Invalid /resources/read JSON")
    }

    pub async fn list_prompts(&self) -> Result<Vec<PromptDescriptor>> {
        let url = format!("{}/prompts", self.base_url);
        let resp = self.http.get(&url).send().await?.error_for_status()?;
        resp.json::<Vec<PromptDescriptor>>()
            .await
            .context("Invalid /prompts JSON")
    }

    pub async fn get_prompt(
        &self,
        name: &str,
        arguments: HashMap<String, String>,
    ) -> Result<GetPromptResponse> {
        let url = format!("{}/prompts/get", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "name": name, "arguments": arguments }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<GetPromptResponse>()
            .await
            .context("Invalid /prompts/get JSON")
    }

    pub async fn list_tools(&self) -> Result<Vec<ToolDescriptor>> {
        let url = format!("{}/tools", self.base_url);
        let resp = self.http.get(&url).send().await?.error_for_status()?;
        resp.json::<Vec<ToolDescriptor>>()
            .await
            .context("Invalid /tools JSON")
    }

    pub async fn read_query(
        &self,
        sql: &str,
        max_rows: Option<usize>,
    ) -> Result<ReadQueryResponse> {
        let url = format!("{}/tools/read_query", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "sql": sql, "max_rows": max_rows }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<ReadQueryResponse>()
            .await
            .context("Invalid /tools/read_query JSON")
    }

    pub async fn paginated_query(
        &self,
        sql: &str,
        page: Option<usize>,
        page_size: Option<usize>,
    ) -> Result<PaginatedQueryResponse> {
        let url = format!("{}/tools/paginated_query", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "sql": sql, "page": page, "page_size": page_size }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<PaginatedQueryResponse>()
            .await
            .context("Invalid /tools/paginated_query JSON")
    }

    pub async fn write_query(&self, sql: &str) -> Result<WriteQueryResponse> {
        let url = format!("{}/tools/write_query", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "sql": sql }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<WriteQueryResponse>()
            .await
            .context("Invalid /tools/write_query JSON")
    }

    pub async fn call_tool(&self, name: &str, arguments: JsonValue) -> Result<CallToolResponse> {
        let url = format!("{}/tools/call", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "name": name, "arguments": arguments }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<CallToolResponse>()
            .await
            .context("Invalid /tools/call JSON")
    }
}