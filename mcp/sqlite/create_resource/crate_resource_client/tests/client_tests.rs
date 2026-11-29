use create_resource_client::SqliteResourcesClient;

#[test]
fn test_resources_client_base_url() {
    let client = SqliteResourcesClient::new("http://127.0.0.1:3003/");
    assert_eq!(client.base_url(), "http://127.0.0.1:3003");
}