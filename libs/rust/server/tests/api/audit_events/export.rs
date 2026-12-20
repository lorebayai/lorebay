use super::support::{AuditedWorld, decode_http_body, json_get, raw_get};

pub(super) fn assert_csv_headers(head: &str, events: u64, private_spaces: u64) {
    for (name, count) in [("events", events), ("private-spaces", private_spaces)] {
        assert!(
            head.to_ascii_lowercase()
                .contains(&format!("lorebay-hidden-{name}: {count}\r\n")),
            "{head}"
        );
    }
    let lower = head.to_ascii_lowercase();
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert!(
        lower.contains("content-type: text/csv; charset=utf-8\r\n"),
        "{head}"
    );
    assert!(
        lower.contains("content-disposition: attachment; filename=\"audit-log.csv\"\r\n"),
        "{head}"
    );
    assert!(
        lower.contains("cache-control: private, no-store\r\n"),
        "{head}"
    );
    assert!(
        lower.contains("x-content-type-options: nosniff\r\n"),
        "{head}"
    );
    assert!(
        lower.contains("content-security-policy: sandbox\r\n"),
        "{head}"
    );
}

pub(super) async fn assert_hidden_csv_counts(
    world: &AuditedWorld,
    query: &str,
    events: u64,
    spaces: u64,
) {
    let path = format!("/v1/namespaces/team/audit-events?{query}");
    let page = json_get(world.internal, &path, &world.alice).await;
    assert_eq!(page["hidden"]["events"], events);
    assert_eq!(page["hidden"]["private_spaces"], spaces);
    let response = raw_get(
        world.internal,
        &format!("{path}&limit=0&cursor=not-a-cursor"),
        &world.alice,
        "Accept: text/csv\r\n",
    )
    .await;
    let (head, _) = decode_http_body(&response);
    assert_csv_headers(&head, events, spaces);
}
