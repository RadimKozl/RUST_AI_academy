use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub default_page_size: usize,
    pub max_page_size: usize,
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
pub struct CallToolResponse {
    pub tool: String,
    pub is_error: bool,
    pub result: JsonValue,
}

#[derive(Debug, Clone, Serialize)]
struct PaginatedQueryPayload<'a> {
    sql: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page_size: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
struct CallToolPayload<'a> {
    name: &'a str,
    arguments: JsonValue,
}

#[derive(Debug, Clone)]
pub struct SqlitePaginatedClient {
    base_url: String,
    http: Client,
}

impl SqlitePaginatedClient {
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

    pub async fn paginated_query(
        &self,
        sql: &str,
        page: Option<usize>,
        page_size: Option<usize>,
    ) -> Result<PaginatedQueryResponse> {
        let url = format!("{}/tools/paginated_query", self.base_url);
        let payload = PaginatedQueryPayload {
            sql,
            page,
            page_size,
        };
        let resp = self
            .http
            .post(&url)
            .json(&payload)
            .send()
            .await
            .with_context(|| format!("Failed POST {url}"))?
            .error_for_status()?;
        resp.json::<PaginatedQueryResponse>()
            .await
            .context("Invalid paginated_query response JSON")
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