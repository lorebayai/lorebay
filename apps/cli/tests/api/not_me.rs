use std::fs::File;
use std::io::Write;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr};
use tokio::time::timeout;

use crate::helpers::{
    Server, WAIT, assert_json_error, assert_success, body, create_entry, knowledge_context,
    show_entry, show_person_request, space_path, terminal, terminal_answer,
};

/// A space where Harbor asks and Juno records its person's words.
struct Team<'a> {
    server: &'a Server,
    space: String,
    harbor: Value,
    juno: Value,
}

impl<'a> Team<'a> {
    async fn new(server: &'a Server, space: String) -> Self {
        let harbor = server.agent("Harbor").await;
        let juno = server.agent("Juno").await;
        Self {
            server,
            space,
            harbor,
            juno,
        }
    }

    async fn post(&self, caller: &Value, path: &str, input: Value) -> Value {
        let path = format!("{}/{path}", space_path(&self.space));
        let token = caller["access_token"].as_str();
        self.server.json(Method::POST, &path, input, token).await
    }

    async fn person(&self, username: &str) -> Value {
        let path = "/api/v1/namespaces/team/people";
        let token = self.server.credentials();
        let token = token["access_token"].as_str();
        let people = self.server.json(Method::GET, path, Value::Null, token);
        let people = people.await;
        let items = people["items"].as_array().unwrap();
        let person = items.iter().find(|person| person["username"] == username);
        person.unwrap()["id"].clone()
    }

    async fn question(&self, username: &str) -> String {
        let input = json!({"to":self.person(username).await,"question":"Which release?"});
        let asked = self.post(&self.harbor, "requests/ask", input).await;
        asked["key"].as_str().unwrap().to_owned()
    }

    async fn relayed_answer(&self) -> String {
        let key = self.question(&self.server.username).await;
        let input = json!({"text":"The first","quote":"Release the first one."});
        let path = format!("requests/{key}/answer");
        self.post(&self.juno, &path, input).await;
        key
    }

    /// Harbor's proposed change of a new entry, as the entry and request keys.
    async fn proposed_change(&self) -> (String, Value) {
        let entry = create_entry(self.server, &self.space, "guide.md", "Guide", "Original").await;
        let entry = entry["key"].as_str().unwrap().to_owned();
        let input = json!({"proposals":[{"action":"change","target_key":entry,"version":1,
            "content":"Changed","rationale":"Improve the guide"}]});
        let proposed = self.post(&self.harbor, "knowledge/propose", input).await;
        (entry, proposed["requests"][0].clone())
    }

    async fn approve(&self, caller: &Value, pending: &Value, quote: Option<&str>) {
        let proposal = &pending["proposals"][0];
        let id = proposal["id"].as_str().unwrap();
        let mut input = json!({"hash":proposal["hash"]});
        if let Some(quote) = quote {
            input["quote"] = json!(quote);
        }
        let path = format!("knowledge/proposals/{id}/approve");
        self.post(caller, &path, input).await;
    }

    async fn relayed_approval(&self) -> (String, String) {
        let (entry, pending) = self.proposed_change().await;
        let quote = Some("Please approve this change.");
        self.approve(&self.juno, &pending, quote).await;
        (entry, pending["key"].as_str().unwrap().to_owned())
    }

    async fn shown(&self, key: &str) -> Value {
        show_person_request(self.server, &self.space, key).await
    }

    /// What the CLI prints after taking back the decision that left `key` waiting again.
    async fn reopened(&self, taken_back: &str, key: &str) -> String {
        let shown = self.shown(key).await;
        assert_eq!(shown["status"], "pending", "{shown}");
        let name = shown["waits_on"]["name"].as_str().unwrap();
        format!("{taken_back} was taken back.\n{key} waits on {name}.\n")
    }
}

/// Starts a command at a terminal and waits until it asks.
async fn asking(server: &Server, args: &[&str]) -> (Child, File, Lines<BufReader<ChildStderr>>) {
    let (mut child, keyboard) = terminal(server, args);
    let mut shown = BufReader::new(child.stderr.take().unwrap()).lines();
    let asked = async { while !shown.next_line().await.unwrap().unwrap().ends_with("[y/N]") {} };
    timeout(WAIT, asked).await.unwrap();
    (child, keyboard, shown)
}

#[tokio::test]
async fn request_not_me_takes_back_a_relayed_answer_without_asking() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let key = team.relayed_answer().await;
    let args = ["request", "not-me", &key, "--space", &team.space, "--json"];

    let output = server.run(&args).await;

    assert_success(&output);
    assert!(output.stderr.is_empty());
    assert_eq!(body(&output)["key"], key.as_str());
    let shown = team.shown(&key).await;
    assert_eq!(body(&output)["status"], "pending");
    assert_eq!(shown["waits_on"]["id"], team.person(&server.username).await);
    let shown = server
        .run(&["request", "show", &key, "--space", &team.space])
        .await;
    let read = String::from_utf8_lossy(&shown.stdout);
    let line = format!("· taken back by {} (Not me)\n", server.username);
    assert!(read.contains(&line), "{read}");
}

#[tokio::test]
async fn knowledge_not_me_previews_first_and_restores_on_yes() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (entry, key) = team.relayed_approval().await;
    let args = ["knowledge", "not-me", &entry, "--space", &team.space];
    let args = [&args[..], &["--version", "2"]].concat();

    let refused = terminal_answer(&server, &args, b"n\n").await;

    assert_eq!(refused.status.code(), Some(2));
    let shown = String::from_utf8_lossy(&refused.stderr);
    let prompt = format!("Take back the approval of {entry}'s v2? [y/N]");
    assert!(
        shown.lines().position(|line| line == prompt) > Some(0),
        "{shown}"
    );
    assert_eq!(show_entry(&server, &team.space, &entry).await["version"], 2);

    let output = server.run(&[&args[..], &["--yes"]].concat()).await;

    assert_success(&output);
    let waits = team.reopened("", &key).await;
    let waits = waits.lines().last().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("The approval of {entry}'s v2 was taken back.\n{entry} is at v3.\n{waits}\n")
    );
    let restored = show_entry(&server, &team.space, &entry).await;
    assert_eq!(restored["content"], "Original");
}

#[tokio::test]
async fn request_not_me_does_not_replay_another_runs_completed_receipt() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (entry, key) = team.relayed_approval().await;
    let args = ["request", "not-me", &key, "--space", &team.space, "--json"];
    let (mut first, mut keyboard, _shown) = asking(&server, &args).await;

    let other = terminal_answer(&server, &args, b"y\n").await;
    assert_success(&other);
    let current = show_entry(&server, &team.space, &entry).await;
    assert_eq!(current["version"], 3);
    keyboard.write_all(b"y\n").unwrap();
    let status = timeout(WAIT, first.wait()).await.unwrap().unwrap();

    assert!(!status.success());
    assert_eq!(show_entry(&server, &team.space, &entry).await, current);
    assert_json_error(&server.run(&args).await, 1, "cli.nothing_to_take_back");
    assert_eq!(server.credentials()["pending"], json!([]));
}
