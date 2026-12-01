use std::collections::HashMap;

use universal_mcp_client::ArxivMcpClient;
use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[test]
fn test_client_trims_trailing_slash() {
    let client = ArxivMcpClient::new("http://127.0.0.1:3007/");
    assert_eq!(client.base_url(), "http://127.0.0.1:3007");
}

#[tokio::test]
async fn test_client_resources_prompts_and_tools() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/resources"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "uri": "arxiv://categories",
                "name": "Featured arXiv Categories",
                "description": "Configured arXiv subject categories.",
                "mime_type": "application/json"
            }
        ])))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/resources/read"))
        .and(body_json(json!({ "uri": "arxiv://categories" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "uri": "arxiv://categories",
            "mime_type": "application/json",
            "content": { "featured_categories": ["cs.AI", "cs.LG"] }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/prompts/get"))
        .and(body_json(json!({
            "name": "summarize_paper",
            "arguments": { "arxiv_id": "2401.00001" }
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": "summarize_paper",
            "description": "Summary prompt for arXiv:2401.00001.",
            "messages": [
                { "role": "system", "content": "Be concise." },
                { "role": "user", "content": "Summarize paper 2401.00001" }
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/tools/paginated_search"))
        .and(body_json(json!({
            "search_query": "cat:cs.AI AND all:agent",
            "page": 1,
            "page_size": 2
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "query": "cat:cs.AI AND all:agent",
            "page": 1,
            "page_size": 2,
            "start": 0,
            "total_results": 5,
            "returned_count": 1,
            "has_more": true,
            "next_page": 2,
            "duration_ms": 12,
            "papers": [
                {
                    "id": "2401.00001",
                    "versioned_id": "2401.00001v1",
                    "title": "Autonomous Rust Agents",
                    "summary": "Paper abstract.",
                    "authors": ["Alice Researcher"],
                    "categories": ["cs.AI"],
                    "primary_category": "cs.AI",
                    "published": "2024-01-10T00:00:00Z",
                    "updated": "2024-01-10T00:00:00Z",
                    "abs_url": "http://arxiv.org/abs/2401.00001v1",
                    "pdf_url": "http://arxiv.org/pdf/2401.00001v1"
                }
            ]
        })))
        .mount(&server)
        .await;

    let client = ArxivMcpClient::new(server.uri());

    let resources = client.list_resources().await.unwrap();
    assert_eq!(resources.len(), 1);
    assert_eq!(resources[0].uri, "arxiv://categories");

    let cats = client.read_resource("arxiv://categories").await.unwrap();
    assert_eq!(cats.content["featured_categories"][0], "cs.AI");

    let prompt = client
        .get_prompt(
            "summarize_paper",
            HashMap::from([("arxiv_id".to_string(), "2401.00001".to_string())]),
        )
        .await
        .unwrap();
    assert_eq!(prompt.messages.len(), 2);

    let paged = client
        .paginated_search("cat:cs.AI AND all:agent", Some(1), Some(2))
        .await
        .unwrap();
    assert_eq!(paged.returned_count, 1);
    assert!(paged.has_more);
    assert_eq!(paged.next_page, Some(2));
    assert_eq!(paged.papers[0].id, "2401.00001");
}