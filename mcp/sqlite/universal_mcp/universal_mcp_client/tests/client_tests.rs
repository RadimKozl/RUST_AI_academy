use universal_mcp_client::UniversalSqliteMcpClient;

#[test]
fn test_universal_client_base_url() {
    let client = UniversalSqliteMcpClient::new("http://127.0.0.1:3006/");
    assert_eq!(client.base_url(), "http://127.0.0.1:3006");
}