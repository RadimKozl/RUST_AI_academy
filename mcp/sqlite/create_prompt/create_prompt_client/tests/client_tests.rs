use create_prompt_client::SqlitePromptsClient;

#[test]
fn test_prompts_client_url() {
    let client = SqlitePromptsClient::new("http://127.0.0.1:3002/");
    assert_eq!(client.base_url(), "http://127.0.0.1:3002");
}