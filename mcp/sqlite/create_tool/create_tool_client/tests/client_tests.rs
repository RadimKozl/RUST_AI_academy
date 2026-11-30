use create_tool_client::SqliteToolsClient;

#[test]
fn test_tools_client_base_url() {
    let client = SqliteToolsClient::new("http://127.0.0.1:3004/");
    assert_eq!(client.base_url(), "http://127.0.0.1:3004");
}