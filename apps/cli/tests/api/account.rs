use std::fs;
use std::io::ErrorKind;
use std::net::TcpListener;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};

use crate::helpers::{CREDENTIALS_FILE, Server, assert_json_error, assert_success, body};

#[tokio::test]
async fn account_delete_prints_and_opens_the_step_up_link() -> Result<()> {
    let server = Server::signed_in().await;
    let (opener, marker) = server.browser_opener();
    let output = server
        .cli(&["account", "delete"])
        .env("BROWSER", &opener)
        .output()
        .await?;
    assert_eq!(
        output.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let link = server.wait_for_browser_url(&marker).await;
    assert!(link.starts_with(&format!("{}/u/", server.url)));
    assert_eq!(
        String::from_utf8(output.stdout)?,
        format!("Open this link in a browser to delete your account: {link}\n")
    );
    fs::remove_file(&marker)?;
    let output = server
        .cli(&["account", "delete", "--json"])
        .env("BROWSER", &opener)
        .output()
        .await?;
    assert_eq!(output.status.code(), Some(5));
    let answer = body(&output);
    assert_eq!(answer["outcome"], "waiting");
    assert_eq!(
        answer["short_link"],
        server.wait_for_browser_url(&marker).await
    );
    assert_success(&server.run(&["profile", "show", "--json"]).await);
    Ok(())
}

#[tokio::test]
async fn account_delete_reports_the_unserved_step_up_page() {
    let server = Server::configured(json!({"release": {"step_up": false}})).await;
    assert_success(&server.login().await);
    let output = server.run(&["account", "delete", "--json"]).await;
    let error = assert_json_error(&output, 7, "server.feature_unsupported");
    assert_eq!(
        error["detail"],
        "This Lorebay server doesn't serve the step-up page that deleting an account takes."
    );
}

#[tokio::test]
async fn account_deletion_surface_hides_and_refuses_the_command() -> Result<()> {
    let server = Server::signed_in().await;
    let path = server.home().join(CREDENTIALS_FILE);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let api = format!("http://{}/api", listener.local_addr()?);
    saved["current"]["server"] = json!(api);
    for entry in saved["sign_ins"].as_array_mut().context("sign-ins")? {
        entry["bases"]["api"] = json!(api);
        entry["surfaces"] = json!(["web_api"]);
    }
    fs::write(path, saved.to_string())?;
    let help = server.run(&["--help"]).await;
    assert_success(&help);
    assert!(!String::from_utf8_lossy(&help.stdout).contains("Delete your account"));
    let output = server.run(&["account", "delete", "--json"]).await;
    assert_eq!(
        assert_json_error(&output, 7, "server.feature_unsupported")["detail"],
        "This Lorebay server doesn't support `account`."
    );
    listener.set_nonblocking(true)?;
    assert_eq!(
        listener.accept().err().context("no server call")?.kind(),
        ErrorKind::WouldBlock
    );
    Ok(())
}
