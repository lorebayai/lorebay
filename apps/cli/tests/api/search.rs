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

    let output = server.run(&["search", "G-1", "--space", "beta"]).await;
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Goals\n  G-1  Launch partners  beta\n  G-1  Launch partners  alpha\nSpaces\n  G 1  g-1\n"
    );

    let none = server.run(&["search", "payroll"]).await;
    assert_success(&none);
    assert!(String::from_utf8_lossy(&none.stdout).starts_with("No matches in "));
}
