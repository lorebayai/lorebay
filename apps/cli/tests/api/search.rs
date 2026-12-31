use serde_json::Value;

use crate::helpers::{Server, assert_success};

#[tokio::test]
async fn lorebay_search_prints_the_key_group_first() {
    let server = Server::signed_in().await;
    for name in ["Alpha", "Beta", "G 1"] {
        assert_success(&server.run(&["space", "create", name]).await);
    }
    for space in ["alpha", "beta"] {
        let goal = server
            .run(&[
                "goal",
                "set",
                "--space",
                space,
                "--outcome",
                "Launch partners",
                "--due",
                "2099-12-05",
                "--check",
                "Partners can sign up",
            ])
            .await;
        assert_success(&goal);
    }

    let json = server
        .run(&["search", "G-1", "--space", "beta", "--json"])
        .await;
    assert_success(&json);
    let body: Value = serde_json::from_slice(&json.stdout).unwrap();
    let [beta, alpha, space] = [
        &body["groups"][0]["items"][0],
        &body["groups"][0]["items"][1],
        &body["groups"][1]["items"][0],
    ]
    .map(|hit| hit["short_link"].as_str().unwrap());
    let output = server.run(&["search", "G-1", "--space", "beta"]).await;
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "Goals\n  G-1  Launch partners  beta  {beta}\n  G-1  Launch partners  alpha  {alpha}\nSpaces\n  G 1  g-1  {space}\n"
        )
    );

    let none = server.run(&["search", "payroll"]).await;
    assert_success(&none);
    assert!(String::from_utf8_lossy(&none.stdout).starts_with("No matches in "));
}
