use std::fs::File;
use std::io::Write;
use std::sync::atomic::Ordering;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr};
use tokio::time::timeout;

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_json_error, assert_success, body, contributor, create,
    create_entry, create_task, knowledge_context, show_entry, show_person_request, space_path,
    terminal, terminal_answer,
};
use crate::network::{LOSE_KNOWLEDGE_WRITE, LOSE_REQUEST_WRITE, Proxy};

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

    async fn approve_new_change(&self, entry: &str, version: i64) {
        let input = json!({"proposals":[{"action":"change","target_key":entry,"version":version,
            "content":"Changed again","rationale":"Improve the guide again"}]});
        let proposed = self.post(&self.harbor, "knowledge/propose", input).await;
        let pending = &proposed["requests"][0];
        let quote = Some("Approve the new change.");
        self.approve(&self.juno, pending, quote).await;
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

    /// Harbor's finished Result, accepted by Juno, as the task and request keys.
    async fn relayed_acceptance(&self) -> (String, String) {
        // A Result asks for review only where someone besides the asker's person could give it.
        self.server.seed_cli_sign_in(SECOND_USERNAME).await;
        let add = ["member", "add", SECOND_USERNAME, "--space", &self.space];
        let add = [&add[..], &["--role", "owner"]].concat();
        assert_success(&self.server.run(&add).await);
        let task = create_task(self.server, &self.space, &self.harbor, "Release").await;
        let task = task["key"].as_str().unwrap().to_owned();
        let finished = self.finish(&task, "Released").await;
        let input = json!({"version":1,"quote":"Accept the release."});
        let path = format!("tasks/{task}/accept");
        self.post(&self.juno, &path, input).await;
        let id = finished["review_request"]["id"].as_str().unwrap();
        let shown = self.shown(id).await;
        (task, shown["key"].as_str().unwrap().to_owned())
    }

    async fn finish(&self, task: &str, headline: &str) -> Value {
        let input = json!({"state":"done","review":true,"result":{"headline":headline}});
        let path = format!("tasks/{task}/finish");
        self.post(&self.harbor, &path, input).await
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
}

#[tokio::test]
async fn request_not_me_previews_and_withdraws_a_relayed_offer() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    contributor(&server, &team.space).await;
    let harbor = server.agent_as("Offerer", SECOND_USERNAME).await;
    let task = create_task(&server, &team.space, &harbor, "Handed over").await;
    let path = format!("tasks/{}/offer", task["task_id"].as_str().unwrap());
    let input = json!({"to":team.person(&server.username).await});
    let asked = team.post(&harbor, &path, input).await;
    let key = asked["key"].as_str().unwrap().to_owned();
    let input = json!({"option":asked["words"]["take_option_id"],"quote":"Take it."});
    team.post(&team.juno, &format!("requests/{key}/answer"), input)
        .await;
    let args = ["request", "not-me", &key, "--space", &team.space];

    let output = terminal_answer(&server, &args, b"y\n").await;

    assert_success(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("Withdraws {key} instead of reopening it")),
        "{stderr}"
    );
    let shown = team.shown(&key).await;
    assert_eq!(shown["status"], "withdrawn");
    assert_eq!(shown["cause"], "not_me");
}

#[tokio::test]
async fn request_not_me_takes_back_the_named_decline_of_an_approval() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let input = json!({"to":team.person(&server.username).await,"action":"Publish"});
    let asked = team
        .post(&team.harbor, "requests/ask-approval", input)
        .await;
    let key = asked["key"].as_str().unwrap();
    let input = json!({"quote":"Do not publish."});
    let path = format!("requests/{key}/decline");
    team.post(&team.juno, &path, input).await;
    let declined = team.shown(key).await;
    let decision = declined["resolution"]["not_me"]["decision"].as_str();
    let args = ["request", "not-me", key, "--space", &team.space];

    let output = server
        .run(&[&args[..], &["--decision", decision.unwrap()]].concat())
        .await;

    assert_success(&output);
    let expected = team.reopened(&format!("{key}'s decline"), key).await;
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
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
async fn request_not_me_asks_before_taking_back_a_knowledge_approval() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (entry, key) = team.relayed_approval().await;
    let args = ["request", "not-me", &key, "--space", &team.space];

    let unasked = server.run(&args).await;

    assert_eq!(unasked.status.code(), Some(2));
    assert!(unasked.stdout.is_empty());
    let shown = String::from_utf8_lossy(&unasked.stderr);
    assert!(shown.lines().count() > 1, "{shown}");
    assert!(shown.contains("Run it again with --yes."), "{shown}");
    assert_eq!(show_entry(&server, &team.space, &entry).await["version"], 2);

    let output = terminal_answer(&server, &args, b"y\n").await;

    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first = format!("The approval of {entry}'s v2 was taken back.\n");
    assert!(stdout.starts_with(&first), "{stdout}");
    assert_eq!(team.shown(&key).await["status"], "pending");
}

#[tokio::test]
async fn request_not_me_refuses_another_runs_confirmed_knowledge_version() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let team = Team::new(server, space).await;
    let (entry, _key) = team.relayed_approval().await;
    let args = [
        "knowledge",
        "not-me",
        &entry,
        "--space",
        &team.space,
        "--json",
    ];
    let (mut first, mut keyboard, mut shown) = asking(server, &args).await;
    let path = format!("knowledge/{entry}/not-me");
    let input = json!({"version":2,"confirm":true});
    team.post(&server.credentials(), &path, input).await;
    team.approve_new_change(&entry, 3).await;
    assert_eq!(show_entry(server, &team.space, &entry).await["version"], 4);

    let (mut other, mut answer, _preview) = asking(server, &args).await;
    proxy.fault.store(LOSE_KNOWLEDGE_WRITE, Ordering::SeqCst);
    answer.write_all(b"y\n").unwrap();
    let lost = timeout(WAIT, other.wait()).await.unwrap().unwrap();
    assert_eq!(lost.code(), Some(8));
    let current = show_entry(server, &team.space, &entry).await;
    assert_eq!(current["version"], 5);
    keyboard.write_all(b"y\n").unwrap();
    let status = timeout(WAIT, first.wait()).await.unwrap().unwrap();

    assert_eq!(status.code(), Some(1));
    let refused = timeout(WAIT, shown.next_line()).await.unwrap().unwrap();
    let refused: Value = serde_json::from_str(&refused.unwrap()).unwrap();
    assert_eq!(refused["code"], "cli.credentials");
    assert_eq!(
        refused["detail"],
        "Another run of this command is changing something else, so nothing was sent. Run it again."
    );
    assert_eq!(show_entry(server, &team.space, &entry).await, current);
    assert_success(&server.run(&args).await);
    assert_eq!(server.credentials()["pending"], json!([]));
}

#[tokio::test]
async fn request_not_me_does_not_replay_another_runs_completed_receipt() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (entry, _key) = team.relayed_approval().await;
    let args = [
        "knowledge",
        "not-me",
        &entry,
        "--space",
        &team.space,
        "--json",
    ];
    let (mut first, mut keyboard, _shown) = asking(&server, &args).await;
    let path = format!("knowledge/{entry}/not-me");
    let input = json!({"version":2,"confirm":true});
    team.post(&server.credentials(), &path, input).await;
    team.approve_new_change(&entry, 3).await;
    assert_eq!(show_entry(&server, &team.space, &entry).await["version"], 4);

    let other = terminal_answer(&server, &args, b"y\n").await;
    assert_success(&other);
    let current = show_entry(&server, &team.space, &entry).await;
    assert_eq!(current["version"], 5);
    keyboard.write_all(b"y\n").unwrap();
    let status = timeout(WAIT, first.wait()).await.unwrap().unwrap();

    assert!(!status.success());
    assert_eq!(show_entry(&server, &team.space, &entry).await, current);
    assert_json_error(&server.run(&args).await, 1, "cli.nothing_to_take_back");
    assert_eq!(server.credentials()["pending"], json!([]));
}

#[tokio::test]
async fn not_me_cancellation_keeps_another_runs_lost_reply_target() {
    for command in ["request", "knowledge"] {
        let proxy = Proxy::start().await;
        proxy.login().await;
        let server = &proxy.server;
        let space = create(server, "Team").await;
        let team = Team::new(server, space).await;
        let (entry, key) = team.relayed_approval().await;
        let args = if command == "request" {
            vec!["request", "not-me", &key, "--space", &team.space, "--json"]
        } else {
            vec![
                "knowledge",
                "not-me",
                &entry,
                "--version",
                "2",
                "--space",
                &team.space,
                "--json",
            ]
        };
        let (mut first, mut keyboard, _shown) = asking(server, &args).await;
        let (mut other, mut answer, _preview) = asking(server, &args).await;
        proxy.fault.store(LOSE_KNOWLEDGE_WRITE, Ordering::SeqCst);
        answer.write_all(b"y\n").unwrap();
        let lost = timeout(WAIT, other.wait()).await.unwrap().unwrap();
        assert_eq!(lost.code(), Some(8));
        let pending = server.credentials()["pending"].clone();

        keyboard.write_all(b"n\n").unwrap();
        let cancelled = timeout(WAIT, first.wait()).await.unwrap().unwrap();
        assert_eq!(cancelled.code(), Some(2));
        let kept = server.credentials()["pending"].clone();
        let again = server.run(&args).await;

        assert_success(&again);
        assert_eq!(body(&again)["entry"]["version"], 3);
        assert_eq!(kept, pending);
        assert_eq!(server.credentials()["pending"], json!([]));
    }
}

#[tokio::test]
async fn request_not_me_previews_and_reopens_a_relayed_acceptance() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (_, key) = team.relayed_acceptance().await;
    let args = ["request", "not-me", &key, "--space", &team.space];

    let output = terminal_answer(&server, &args, b"y\n").await;

    assert_success(&output);
    let shown = String::from_utf8_lossy(&output.stderr);
    let prompt = format!("Take back {key}'s acceptance? [y/N]");
    assert!(
        shown.lines().position(|line| line == prompt) > Some(0),
        "{shown}"
    );
    let expected = team.reopened(&format!("{key}'s acceptance"), &key).await;
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

#[tokio::test]
async fn request_not_me_takes_nothing_back_when_the_preview_changed() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (task, key) = team.relayed_acceptance().await;
    let args = ["request", "not-me", &key, "--space", &team.space, "--json"];
    let (mut child, mut keyboard, mut shown) = asking(&server, &args).await;
    // Another owner's verdict on the same version changes what taking the acceptance back undoes.
    let reviewer = server.web_session(SECOND_USERNAME).await;
    let path = format!(
        "/v1/namespaces/team/spaces/{}/tasks/{task}/return",
        team.space
    );
    let input = json!({"version":1,"review_revision":1,"reason":"Wait"});
    server
        .internal_json(Method::POST, &path, input, Some(&reviewer))
        .await;

    keyboard.write_all(b"y\n").unwrap();
    let refused = timeout(WAIT, shown.next_line()).await.unwrap().unwrap();

    let refused: Value = serde_json::from_str(&refused.unwrap()).unwrap();
    assert_eq!(refused["code"], "request.preview_changed");
    let status = timeout(WAIT, child.wait()).await.unwrap().unwrap();
    assert!(!status.success());
    let standing = team.shown(&key).await;
    assert_eq!(standing["status"], "resolved");
    assert_eq!(standing["resolution"]["not_me"]["state"], "available");
}

#[tokio::test]
async fn not_me_commands_change_nothing_when_there_is_nothing_to_take_back() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    contributor(&server, &team.space).await;
    let own = team.question(&server.username).await;
    let person = server.credentials();
    let answer = format!("requests/{own}/answer");
    team.post(&person, &answer, json!({"text":"Mine"})).await;
    let theirs = team.question(SECOND_USERNAME).await;
    let other = server.agent_as("Other", SECOND_USERNAME).await;
    let answer = format!("requests/{theirs}/answer");
    let relayed = json!({"text":"Theirs","quote":"Say theirs."});
    team.post(&other, &answer, relayed).await;
    let gone = team.relayed_answer().await;
    let decided = team.shown(&gone).await;
    let decision = decided["resolution"]["not_me"]["decision"]
        .as_str()
        .unwrap();
    let again = ["request", "not-me", &gone, "--space", &team.space];
    assert_success(&server.run(&again).await);
    let (entry, pending) = team.proposed_change().await;
    team.approve(&person, &pending, None).await;
    let space = team.space.as_str();

    let nothing = (1, "cli.nothing_to_take_back");
    for (args, (exit, code)) in [
        (vec!["request", "not-me", &own], nothing),
        (vec!["request", "not-me", &theirs], nothing),
        (vec!["request", "not-me", &gone], nothing),
        (
            vec!["knowledge", "not-me", &entry, "--version", "2"],
            (2, "validation.failed"),
        ),
        (
            vec!["request", "not-me", &gone, "--decision", decision],
            (4, "not_found.generic"),
        ),
    ] {
        let args = [&args[..], &["--space", space, "--yes", "--json"]].concat();
        assert_json_error(&server.run(&args).await, exit, code);
    }
    assert_eq!(team.shown(&own).await["status"], "resolved");
    assert_eq!(team.shown(&theirs).await["status"], "resolved");
    assert_eq!(show_entry(&server, space, &entry).await["version"], 2);
}

#[tokio::test]
async fn request_not_me_resends_the_confirmed_preview_after_a_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let team = Team::new(server, space).await;
    let (task, key) = team.relayed_acceptance().await;
    let args = ["request", "not-me", &key, "--space", &team.space];
    let (mut child, mut keyboard, _shown) = asking(server, &args).await;
    proxy.fault.store(LOSE_REQUEST_WRITE, Ordering::SeqCst);
    keyboard.write_all(b"y\n").unwrap();
    let status = timeout(WAIT, child.wait()).await.unwrap().unwrap();
    assert_eq!(status.code(), Some(8));

    let again = server.run(&args).await;

    assert_success(&again);
    let expected = team.reopened(&format!("{key}'s acceptance"), &key).await;
    assert_eq!(String::from_utf8_lossy(&again.stdout), expected);
    let path = format!(
        "{}/tasks/{task}?include_results=true",
        space_path(&team.space)
    );
    let token = server.credentials();
    let token = token["access_token"].as_str();
    let read = server.json(Method::GET, &path, Value::Null, token).await;
    let verdicts = read["results"]["items"][0]["verdicts"].as_array().unwrap();
    assert_eq!(verdicts.len(), 1, "{read}");
    assert!(!verdicts[0]["voided_by"].is_null(), "{read}");
}
