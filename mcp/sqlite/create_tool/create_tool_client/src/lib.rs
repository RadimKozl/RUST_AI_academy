use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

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

#[derive(Debug, Clone, Serialize)]
struct ReadQueryPayload<'a> {
    sql: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_rows: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
struct WriteQueryPayload<'a> {
    sql: &'a str,
}

#[derive(Debug, Clone, Serialize)]
struct CallToolPayload<'a> {
    name: &'a str,
    arguments: JsonValue,
}

#[derive(Debug, Clone)]
pub struct SqliteToolsClient {
    base_url: String,
    http: Client,
}

impl SqliteToolsClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: Client::new(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn list_tools(&self) -> Result<Vec<ToolDescriptor>> {
        let url = format!("{}/tools", self.base_url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed GET {url}"))?
            .error_for_status()?;
        resp.json::<Vec<ToolDescriptor>>()
            .await
            .context("Invalid tools list JSON")
    }

    pub async fn read_query(
        &self,
        sql: &str,
        max_rows: Option<usize>,
    ) -> Result<ReadQueryResponse> {
        let url = format!("{}/tools/read_query", self.base_url);
        let payload = ReadQueryPayload { sql, max_rows };
        let resp = self
            .http
            .post(&url)
            .json(&payload)
            .send()
            .await
            .with_context(|| format!("Failed POST {url}"))?
            .error_for_status()?;
        resp.json::<ReadQueryResponse>()
            .await
            .context("Invalid read_query response JSON")
    }

    pub async fn write_query(&self, sql: &str) -> Result<WriteQueryResponse> {
        let url = format!("{}/tools/write_query", self.base_url);
        let payload = WriteQueryPayload { sql };
        let resp = self
            .http
            .post(&url)
            .json(&payload)
            .send()
            .await
            .with_context(|| format!("Failed POST {url}"))?
            .error_for_status()?;
        resp.json::<WriteQueryResponse>()
            .await
            .context("Invalid write_query response JSON")
    }

    pub async fn call_tool(&self, name: &str, arguments: JsonValue) -> Result<CallToolResponse> {
        let url = format!("{}/tools/call", self.base_url);
        let payload = CallToolPayload { name, arguments };
        let resp = self
            .http
            .post(&url)
            .json(&payload)
            .send()
            .await
            .with_context(|| format!("Failed POST {url}"))?
            .error_for_status()?;
        resp.json::<CallToolResponse>()
            .await
            .context("Invalid call_tool response JSON")
    }
}