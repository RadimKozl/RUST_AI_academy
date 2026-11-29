use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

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

fn encode_query_param(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct SqliteResourcesClient {
    base_url: String,
    http: Client,
}

impl SqliteResourcesClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: Client::new(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn list_resources(&self) -> Result<Vec<ResourceDescriptor>> {
        let url = format!("{}/resources", self.base_url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed GET {url}"))?
            .error_for_status()?;
        resp.json::<Vec<ResourceDescriptor>>()
            .await
            .context("Invalid resources list JSON")
    }

    pub async fn read_resource(&self, uri: &str) -> Result<ReadResourceResponse> {
        let url = format!(
            "{}/resources/read?uri={}",
            self.base_url,
            encode_query_param(uri)
        );
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed GET {url}"))?
            .error_for_status()?;
        resp.json::<ReadResourceResponse>()
            .await
            .context("Invalid resource content JSON")
    }
}