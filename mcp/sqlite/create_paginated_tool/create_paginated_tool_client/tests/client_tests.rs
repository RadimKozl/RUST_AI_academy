use create_paginated_tool_client::SqlitePaginatedClient;

#[test]
fn test_paginated_client_base_url() {
    let client = SqlitePaginatedClient::new("http://127.0.0.1:3005/");
    assert_eq!(client.base_url(), "http://127.0.0.1:3005");
}