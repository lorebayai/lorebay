use std::fs::File;
use std::io::Write;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr};
use tokio::time::timeout;

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_json_error, assert_success, body, create, create_entry,
    create_task, knowledge_context, result_page, show_entry, show_person_request, space_path, team,
    terminal, terminal_answer,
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

    async fn delivered_task(&self, title: &str) -> Value {
        let task = create_task(self.server, &self.space, &self.harbor, title).await;
        let id = task["task_id"].as_str().unwrap();
        let path = format!("tasks/{id}/finish");
        let input = json!({"state":"done","result":{"headline":title,"next":"Check"}});
        let done = self.post(&self.harbor, &path, input).await;
        assert_eq!(done["outcome"], "done");
        task
    }

    async fn verdict(&self, caller: &Value, key: &str, verb: &str, input: Value) -> String {
        let path = format!("tasks/{key}/{verb}");
        let answer = self.post(caller, &path, input).await;
        answer["verdict"]["id"].as_str().unwrap().to_owned()
    }

    async fn relayed_verdict(&self, title: &str, verb: &str) -> (String, String, String) {
        let task = self.delivered_task(title).await;
        let id = task["task_id"].as_str().unwrap().to_owned();
        let key = task["key"].as_str().unwrap().to_owned();
        let input = if verb == "return" {
            json!({"version":1,"reason":"Needs proof","review_revision":0,"quote":"Return it."})
        } else {
            json!({"version":1,"quote":"Accept it."})
        };
        let verdict = self.verdict(&self.juno, &key, verb, input).await;
        (id, key, verdict)
    }

    async fn verdict_voided(&self, key: &str, id: &str) -> bool {
        let results = result_page(self.server, &self.space, key).await;
        let verdict = results["items"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|item| item["verdicts"].as_array().into_iter().flatten())
            .find(|verdict| verdict["id"] == id)
            .unwrap();
        verdict["voided_by"].is_object()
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

fn not_me_args<'a>(
    target: &'a str,
    space: &'a str,
    id: &'a str,
    extra: &[&'a str],
) -> Vec<&'a str> {
    let mut args = vec!["task", "not-me", target, "--space", space, "--decision", id];
    args.extend_from_slice(extra);
    args
}

#[tokio::test]
async fn task_not_me_previews_first_and_voids_on_yes() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (_, key, verdict) = team.relayed_verdict("Delivered work", "accept").await;
    let args = not_me_args(&key, &team.space, &verdict, &[]);

    let refused = terminal_answer(&server, &args, b"n\n").await;
    assert_eq!(refused.status.code(), Some(2));
    let shown = String::from_utf8_lossy(&refused.stderr);
    let prompt = format!("Take back verdict {verdict} on {key}? [y/N]");
    assert!(shown.lines().position(|l| l == prompt) > Some(0), "{shown}");
    assert!(!team.verdict_voided(&key, &verdict).await);

    let taken = terminal_answer(&server, &args, b"y\n").await;
    assert_success(&taken);
    let text = String::from_utf8_lossy(&taken.stdout);
    assert!(
        text.contains(&verdict) && text.contains("is now:"),
        "{text}"
    );
    assert!(team.verdict_voided(&key, &verdict).await);
}

#[tokio::test]
async fn task_show_prints_verdict_id_task_not_me_takes_back() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (task_id, key, verdict) = team.relayed_verdict("Claimed again", "return").await;
    team.post(&team.harbor, &format!("tasks/{task_id}/claim"), json!({}))
        .await;

    let shown = server
        .run(&["task", "show", &key, "--space", &team.space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    let line = text.lines().find(|l| l.contains(&verdict)).expect(&text);
    let parsed = line.trim().split_whitespace().next().unwrap();
    assert_eq!(parsed, verdict);

    let args = [
        "task",
        "not-me",
        &task_id,
        "--decision",
        parsed,
        "--yes",
        "--json",
    ];
    let output = server.run(&args).await;
    assert_success(&output);
    let answer = body(&output);
    assert_eq!(
        (&answer["task_id"], &answer["decision"]),
        (&json!(task_id), &json!(verdict))
    );
    assert!(team.verdict_voided(&key, &verdict).await);
}

#[tokio::test]
async fn task_not_me_changes_nothing_without_terminal() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (_, key, verdict) = team.relayed_verdict("No terminal", "accept").await;
    let args = not_me_args(&key, &team.space, &verdict, &[]);

    let output = server.run(&args).await;
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let cancel = "This needs confirming. Run it again with --yes.";
    assert!(
        stderr.lines().position(|l| l == cancel) > Some(0),
        "{stderr}"
    );
    assert!(!team.verdict_voided(&key, &verdict).await);
}

#[tokio::test]
async fn task_not_me_takes_back_nothing_when_preview_changed() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (task_id, key, verdict) = team.relayed_verdict("Preview drifted", "return").await;
    let args = not_me_args(&key, &team.space, &verdict, &["--json"]);
    let (mut child, mut keyboard, mut shown) = asking(&server, &args).await;

    team.post(&team.harbor, &format!("tasks/{task_id}/claim"), json!({}))
        .await;
    keyboard.write_all(b"y\n").unwrap();
    let mut last = String::new();
    while let Some(line) = shown.next_line().await.unwrap() {
        if !line.is_empty() {
            last = line;
        }
    }
    assert!(
        !timeout(WAIT, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    let error: Value = serde_json::from_str(&last).unwrap();
    assert_eq!(error["code"], "request.preview_changed", "{last}");
    assert!(!team.verdict_voided(&key, &verdict).await);
}

#[tokio::test]
async fn task_not_me_refuses_someone_elses_verdict() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let add = [
        "member",
        "add",
        SECOND_USERNAME,
        "--space",
        &space,
        "--role",
        "contributor",
    ];
    assert_success(&server.run(&add).await);
    let team = Team::new(&server, space).await;
    let (_, key, verdict) = team.relayed_verdict("Ana only", "accept").await;
    let args = not_me_args(&key, &team.space, &verdict, &["--yes", "--json"]);

    assert_json_error(
        &server.run_as(SECOND_USERNAME, &args).await,
        4,
        "not_found.generic",
    );
    assert!(!team.verdict_voided(&key, &verdict).await);
}

#[tokio::test]
async fn task_not_me_refuses_own_verdict() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let task = team.delivered_task("Own accept").await;
    let key = task["key"].as_str().unwrap();
    let owner = server.credentials();
    let verdict = team
        .verdict(&owner, key, "accept", json!({"version":1}))
        .await;
    let args = not_me_args(key, &team.space, &verdict, &["--yes", "--json"]);

    assert_json_error(&server.run(&args).await, 2, "validation.failed");
    assert!(!team.verdict_voided(key, &verdict).await);
}

#[tokio::test]
async fn task_not_me_refuses_already_voided_verdict() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (_, key, verdict) = team.relayed_verdict("Twice", "accept").await;
    let args = not_me_args(&key, &team.space, &verdict, &["--yes", "--json"]);

    assert_success(&server.run(&args).await);
    assert_json_error(&server.run(&args).await, 4, "not_found.generic");
    assert!(team.verdict_voided(&key, &verdict).await);
}
