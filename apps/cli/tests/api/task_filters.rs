use crate::helpers::{
    FILTER_AGENT, FILTER_KEYWORD, assert_filter_errors, assert_filtered_pages, assert_success,
    filtered_tasks, list_items, task_key,
};

#[tokio::test]
async fn task_list_returns_matching_tasks_when_filtered() {
    let (mut server, space) = filtered_tasks().await;
    for mode in ["human", "json"] {
        assert_filtered_pages(
            &server,
            &space,
            &[
                "--person",
                &server.username,
                "--agent",
                FILTER_AGENT,
                "--state",
                "working",
                "--keyword",
                FILTER_KEYWORD,
            ],
            mode,
        )
        .await;
        assert_filtered_pages(
            &server,
            &space,
            &[
                "--own-open",
                "--agent",
                FILTER_AGENT,
                "--keyword",
                FILTER_KEYWORD,
            ],
            mode,
        )
        .await;
    }
    let ended = server
        .run(&[
            "task", "list", "--space", &space, "--state", "canceled", "--json",
        ])
        .await;
    assert_success(&ended);
    assert_eq!(list_items(&ended).len(), 1);
    assert_eq!(list_items(&ended)[0]["key"], task_key(6));
    let empty = server
        .run(&[
            "task", "list", "--space", &space, "--person", "unknown", "--json",
        ])
        .await;
    assert_success(&empty);
    assert!(empty.stdout.is_empty());
    assert!(empty.stderr.is_empty());
    assert_filter_errors(&mut server, &space).await;
}
