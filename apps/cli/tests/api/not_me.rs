use std::fs::File;
use std::io::Write;
use std::sync::atomic::Ordering;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr};
use tokio::time::{Duration, Instant, sleep, timeout};

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, admit_agent, assert_json_error, assert_success, body, create,
    create_entry, create_gated_space, create_task, knowledge_context, list_items, next_command,
    result_page, run_in_home, save_agent_credentials, show_entry, show_person_request, space_path,
    stdout_json_lines, team, terminal, terminal_answer,
};
use crate::network::{DROP_TASK_NOT_ME, LOSE_TASK_NOT_ME, Proxy};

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

    async fn delivered_verdict(
        &self,
        title: &str,
        caller: &Value,
        verb: &str,
    ) -> (String, String, String) {
        let task = create_task(self.server, &self.space, &self.harbor, title).await;
        let id = task["task_id"].as_str().unwrap().to_owned();
        let key = task["key"].as_str().unwrap().to_owned();
        let done = json!({"state":"done","result":{"headline":title,"next":"Check"}});
        self.post(&self.harbor, &format!("tasks/{id}/finish"), done)
            .await;
        let mut input = if verb == "return" {
            json!({"version":1,"reason":"Needs proof","review_revision":0})
        } else {
            json!({"version":1})
        };
        if caller == &self.juno {
            input["quote"] = json!("On my behalf.");
        }
        let ans = self
            .post(caller, &format!("tasks/{key}/{verb}"), input)
            .await;
        (id, key, ans["verdict"]["id"].as_str().unwrap().to_owned())
    }

    async fn voided(&self, key: &str, id: &str) -> bool {
        let page = result_page(self.server, &self.space, key).await;
        let items = page["items"].as_array().unwrap().iter();
        let verdict = items
            .flat_map(|item| item["verdicts"].as_array().into_iter().flatten())
            .find(|v| v["id"] == id)
            .unwrap();
        let field = verdict.get("voided_by").unwrap();
        assert!(field.is_null() || field.is_object());
        field.is_object()
    }

    async fn preview(&self, key: &str, id: &str) -> Vec<String> {
        let url = format!(
            "{}/api{}/tasks/{key}/not-me",
            self.server.url,
            space_path(&self.space)
        );
        let token = self.server.credentials()["access_token"]
            .as_str()
            .unwrap()
            .to_owned();
        let body: Value = self
            .server
            .client
            .post(url)
            .header("Lorebay-Client-Address", "127.0.0.1")
            .header(
                "Lorebay-Device",
                "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE",
            )
            .bearer_auth(token)
            .json(&json!({"decision": id}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        serde_json::from_value(body["preview"].clone()).unwrap()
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
async fn request_list_relayed_shows_answer_and_recorded_words() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let key = team.relayed_answer().await;

    let output = server
        .run(&[
            "request",
            "list",
            "--relayed",
            "--space",
            &team.space,
            "--agent",
            "Juno",
        ])
        .await;
    assert_success(&output);
    let words = String::from_utf8(output.stdout).unwrap();
    assert!(
        words.contains(&key) && words.contains("The first"),
        "{words}"
    );
    assert_eq!(
        words.matches("Release the first one.").count(),
        1,
        "{words}"
    );
    assert!(words.contains("lorebay request not-me"), "{words}");
}

#[tokio::test]
async fn request_list_relayed_prints_blocked_goal_answer_once() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    team.post(
        &server.credentials(),
        "goals",
        json!({"title":"Launch plan", "outcome":"Ship the release",
            "checks":[{"wording":"Ready"}], "due":"2099-12-31"}),
    )
    .await;
    team.post(&team.harbor, "goals/G-1/pursue", json!({})).await;
    team.post(
        &team.harbor,
        "goals/G-1/block",
        json!({"on":server.username, "needs":"Vendor login"}),
    )
    .await;
    let answer = "Use the team vault";
    team.post(
        &team.juno,
        "goals/G-1/answer",
        json!({"answer":answer, "quote":answer}),
    )
    .await;

    let output = server.run(&["request", "list", "--relayed"]).await;
    assert_success(&output);
    let words = String::from_utf8(output.stdout).unwrap();
    assert!(
        words.contains("blocked goal") && words.contains("Answered"),
        "{words}"
    );
    assert_eq!(words.matches(answer).count(), 1, "{words}");
}

#[tokio::test]
async fn request_list_relayed_keeps_space_on_shared_channel_continuation() {
    let server =
        Server::signed_in_with(json!({"capacity": {"advanced": {"pages": {"list": 1}}}})).await;
    let space = create(&server, "Team").await;
    let team = Team::new(&server, space).await;
    team.relayed_answer().await;
    team.relayed_answer().await;
    let tokens = server.posting_agent("Shared bot").await;
    let agent = save_agent_credentials(&server, "shared-relays", &tokens);
    let args = [
        "request",
        "list",
        "--relayed",
        "--space",
        &team.space,
        "--json",
    ];
    let output = run_in_home(&server, &agent, &args, None).await;
    assert_success(&output);
    let next = next_command(&output).unwrap();
    assert!(
        next.contains(&format!("--space '{}'", team.space)),
        "{next}"
    );
    let cursor = next
        .strip_suffix(" --json")
        .unwrap()
        .rsplit_once(" --after ")
        .unwrap()
        .1
        .trim_matches('\'');
    let mut continued = args.to_vec();
    continued.extend(["--after", cursor]);
    let second = run_in_home(&server, &agent, &continued, None).await;
    assert_success(&second);
    assert!(next_command(&second).is_none());
}

#[tokio::test]
async fn request_list_relayed_prints_session_start() {
    let server = Server::signed_in().await;
    let (_, space_id) = create_gated_space(&server, "Team", "Prefer terse replies").await;
    let agent = admit_agent(&server, "relay-start", "Juno", &space_id).await;
    let output = run_in_home(
        &server,
        &agent,
        &["request", "list", "--relayed", "--json"],
        None,
    )
    .await;
    assert_success(&output);
    let lines = stdout_json_lines(&output);
    assert!(
        lines
            .iter()
            .any(|line| line["session_start"]["text"].is_string()),
        "{lines:?}"
    );
}

#[tokio::test]
async fn request_list_relayed_names_exact_standalone_verdict() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let (task, _, decision) = team
        .delivered_verdict("Check the guide", &team.juno, "accept")
        .await;

    let output = server
        .run(&["request", "list", "--relayed", "--json"])
        .await;

    assert_success(&output);
    let items = list_items(&output);
    assert!(items[0]["request"].is_null());
    assert_eq!(items[0]["target"]["id"], task);
    assert_eq!(items[0]["not_me"]["task"]["task_id"], task);
    assert_eq!(items[0]["not_me"]["decision"], decision);
    let command = items[0]["not_me_command"].as_str().unwrap();
    assert!(
        command.starts_with(&format!(
            "lorebay task not-me {task} --decision {decision} "
        )),
        "{command}"
    );
}

#[tokio::test]
async fn request_list_relayed_names_exact_knowledge_mark() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let entry = create_entry(&server, &team.space, "guide.md", "Guide", "Original").await;
    team.post(
        &team.juno,
        "knowledge/guide.md/up-to-date",
        json!({"version":1, "quote":"The guide is current."}),
    )
    .await;

    let output = server
        .run(&["request", "list", "--relayed", "--json"])
        .await;

    assert_success(&output);
    let items = list_items(&output);
    assert_eq!(items[0]["target"]["id"], entry["id"]);
    assert_eq!(items[0]["target"]["version"], 1);
    assert_eq!(items[0]["not_me"]["entry"]["id"], entry["id"]);
    assert_eq!(items[0]["not_me"]["mark"], items[0]["id"]);
    let command = items[0]["not_me_command"].as_str().unwrap();
    let id = entry["id"].as_str().unwrap();
    let mark = items[0]["id"].as_str().unwrap();
    assert!(
        command.starts_with(&format!("lorebay knowledge not-me {id} --mark {mark} ")),
        "{command}"
    );
}

#[tokio::test]
async fn request_not_me_takes_back_a_relayed_answer_without_asking() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let key = team.relayed_answer().await;
    let deadline = Instant::now() + WAIT;
    loop {
        let output = server.run(&["inbox", "list", "--json"]).await;
        assert_success(&output);
        if let Some(update) = list_items(&output)
            .iter()
            .find(|item| item["kind"] == "relayed")
        {
            let id = update["id"].as_str().unwrap();
            let api = server.run(&["inbox", "show", id, "--json"]).await;
            assert_success(&api);
            let command = body(&api)["not_me_command"].as_str().unwrap().to_owned();
            let shown = server.run(&["inbox", "show", id]).await;
            assert_success(&shown);
            assert!(
                String::from_utf8_lossy(&shown.stdout).ends_with(&format!("Not me: {command}\n"))
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Inbox relay update did not arrive: {output:?}"
        );
        sleep(Duration::from_millis(50)).await;
    }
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
async fn request_show_prints_the_pending_batch_child_relay() {
    let (server, space) = knowledge_context().await;
    let team = Team::new(&server, space).await;
    let proposed = team
        .post(
            &team.harbor,
            "knowledge/propose",
            json!({"proposals": [
                {"action":"create", "path":"guide.md", "summary":"Guide", "content":"First", "rationale":"Publish the guide"},
                {"action":"create", "path":"manual.md", "summary":"Manual", "content":"Second", "rationale":"Document the steps"}
            ]}),
        )
        .await;
    let pending = &proposed["requests"][0];
    let quote = "Please approve the guide.";
    team.approve(&team.juno, pending, Some(quote)).await;

    let key = pending["key"].as_str().unwrap();
    let output = server
        .run(&["request", "show", key, "--space", &team.space])
        .await;
    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    let sections = text.split("Proposal: ").collect::<Vec<_>>();
    let [header, first, second] = sections.as_slice() else {
        panic!("{text}")
    };
    let proposals = pending["proposals"].as_array().unwrap();
    let id = proposals[0]["id"].as_str().unwrap();
    let entry = proposals[0]["target"]["id"].as_str().unwrap();
    let relayed = [first, second]
        .into_iter()
        .find(|section| section.starts_with(id))
        .unwrap();
    assert!(
        relayed.lines().any(|line| line.starts_with("Channel: ")
            && line.contains("relayed by")
            && line.contains("Juno")),
        "{text}"
    );
    assert!(
        relayed.contains(&format!("Quoted words: {quote}\n")),
        "{text}"
    );
    assert!(header.contains("Status: pending\n"), "{text}");
    assert_eq!(text.matches("Not me:").count(), 1, "{text}");
    assert_eq!(text.matches("Quoted words:").count(), 1, "{text}");
    assert_printed_knowledge_take_back(&team, key, id, entry, relayed).await;
}

async fn assert_printed_knowledge_take_back(
    team: &Team<'_>,
    key: &str,
    id: &str,
    entry: &str,
    relayed: &str,
) {
    let command = relayed
        .lines()
        .find_map(|line| line.strip_prefix("Not me: lorebay "))
        .unwrap();
    assert!(
        command.starts_with(&format!("knowledge not-me {entry} --version 1 --space ")),
        "{relayed}"
    );
    let mut args: Vec<_> = command.split_whitespace().collect();
    args.push("--yes");
    let taken_back = team.server.run(&args).await;
    assert_success(&taken_back);
    let receipt = String::from_utf8_lossy(&taken_back.stdout);
    assert!(receipt.contains("was taken back."), "{receipt}");
    let shown = team.shown(key).await;
    let reopened = shown["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|proposal| proposal["id"] == id)
        .unwrap();
    assert_eq!(reopened["status"], "pending", "{shown}");
    assert!(reopened["taken_back_by"].is_string(), "{shown}");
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

fn task_args<'a>(
    target: &'a str,
    space: Option<&'a str>,
    id: &'a str,
    extra: &[&'a str],
) -> Vec<&'a str> {
    let mut args = vec!["task", "not-me", target, "--decision", id];
    if let Some(space) = space {
        args.extend(["--space", space]);
    }
    args.extend_from_slice(extra);
    args
}

fn assert_stderr_lines(stderr: &[u8], expected: &[String], tail: &[&str]) {
    let text = String::from_utf8_lossy(stderr);
    let mut want: Vec<&str> = expected.iter().map(String::as_str).collect();
    want.extend_from_slice(tail);
    assert_eq!(text.lines().collect::<Vec<_>>(), want, "{text}");
}

#[tokio::test]
async fn task_not_me_previews_first_and_voids_on_yes() {
    let (server, space) = knowledge_context().await;
    let t = Team::new(&server, space).await;
    let (_, key, vid) = t.delivered_verdict("Delivered", &t.juno, "accept").await;
    let expected = t.preview(&key, &vid).await;
    let args = task_args(&key, Some(&t.space), &vid, &[]);
    let no = terminal_answer(&server, &args, b"n\n").await;
    assert_eq!(no.status.code(), Some(2));
    let ask = format!("Take back verdict {vid} on {key}? [y/N]");
    assert_stderr_lines(&no.stderr, &expected, &[&ask, CANCEL_LINE]);
    assert!(!t.voided(&key, &vid).await);
    let yes = terminal_answer(&server, &args, b"y\n").await;
    assert_success(&yes);
    let out = String::from_utf8_lossy(&yes.stdout);
    assert!(out.contains(&vid) && out.contains("is now:"), "{out}");
    assert!(t.voided(&key, &vid).await);
}

#[tokio::test]
async fn task_show_prints_verdict_id_task_not_me_takes_back() {
    let (server, space) = knowledge_context().await;
    let t = Team::new(&server, space).await;
    let (tid, key, vid) = t.delivered_verdict("Claimed", &t.juno, "return").await;
    t.post(&t.harbor, &format!("tasks/{tid}/claim"), json!({}))
        .await;
    let shown = server
        .run(&["task", "show", &key, "--space", &t.space])
        .await;
    assert_success(&shown);
    let out = String::from_utf8_lossy(&shown.stdout);
    let parsed = out.lines().find(|l| l.contains(&vid)).expect(&out);
    let parsed = parsed.split_whitespace().next().unwrap();
    assert_eq!(parsed, vid);
    let run = server
        .run(&task_args(&tid, None, parsed, &["--yes", "--json"]))
        .await;
    assert_success(&run);
    let ans = body(&run);
    assert_eq!(
        (&ans["task_id"], &ans["decision"]),
        (&json!(tid), &json!(vid))
    );
    assert!(t.voided(&key, &vid).await);
}

#[tokio::test]
async fn task_not_me_changes_nothing_without_terminal() {
    let (server, space) = knowledge_context().await;
    let t = Team::new(&server, space).await;
    let (_, key, vid) = t.delivered_verdict("No tty", &t.juno, "accept").await;
    let expected = t.preview(&key, &vid).await;
    let out = server
        .run(&task_args(&key, Some(&t.space), &vid, &[]))
        .await;
    assert_eq!(out.status.code(), Some(2));
    assert_stderr_lines(&out.stderr, &expected, &[CANCEL_LINE]);
    assert!(!t.voided(&key, &vid).await);
}

#[tokio::test]
async fn task_not_me_nonterminal_and_overlapping_retries_replay() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Team").await;
    let t = Team::new(&proxy.server, space).await;
    let (_, key, vid) = t.delivered_verdict("Retry", &t.juno, "accept").await;
    let expected = t.preview(&key, &vid).await;
    let args = task_args(&key, Some(&t.space), &vid, &[]);
    proxy.fault.store(LOSE_TASK_NOT_ME, Ordering::SeqCst);
    let lost = terminal_answer(&proxy.server, &args, b"y\n").await;
    assert_eq!(lost.status.code(), Some(8));
    assert!(t.voided(&key, &vid).await);

    let out = proxy.server.run(&args).await;
    assert_eq!(out.status.code(), Some(2));
    assert_stderr_lines(&out.stderr, &expected, &[CANCEL_LINE]);

    let (mut first, mut first_keys, _) = asking(&proxy.server, &args).await;
    let (mut second, mut second_keys, _) = asking(&proxy.server, &args).await;
    first_keys.write_all(b"y\n").unwrap();
    assert!(
        timeout(WAIT, first.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    second_keys.write_all(b"y\n").unwrap();
    assert!(
        timeout(WAIT, second.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[tokio::test]
async fn task_not_me_rejected_overlap_retry_shows_new_preview() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Team").await;
    let t = Team::new(&proxy.server, space).await;
    let (tid, key, vid) = t
        .delivered_verdict("Stale overlap", &t.juno, "return")
        .await;
    let args = task_args(&key, Some(&t.space), &vid, &[]);
    proxy.fault.store(DROP_TASK_NOT_ME, Ordering::SeqCst);
    let lost = terminal_answer(&proxy.server, &args, b"y\n").await;
    assert_eq!(lost.status.code(), Some(8));

    let (mut first, mut first_keys, _) = asking(&proxy.server, &args).await;
    let (mut second, mut second_keys, _) = asking(&proxy.server, &args).await;
    t.post(&t.harbor, &format!("tasks/{tid}/claim"), json!({}))
        .await;
    let fresh = t.preview(&key, &vid).await;
    first_keys.write_all(b"y\n").unwrap();
    let code = timeout(WAIT, first.wait()).await.unwrap().unwrap().code();
    assert_eq!(code, Some(1));
    second_keys.write_all(b"n\n").unwrap();
    let code = timeout(WAIT, second.wait()).await.unwrap().unwrap().code();
    assert_eq!(code, Some(2));

    let next = proxy.server.run(&args).await;
    assert_eq!(next.status.code(), Some(2));
    assert_stderr_lines(&next.stderr, &fresh, &[CANCEL_LINE]);
    assert!(!t.voided(&key, &vid).await);
}

const CANCEL_LINE: &str = "This needs confirming. Run it again with --yes.";

#[tokio::test]
async fn task_not_me_takes_back_nothing_when_preview_changed() {
    let (server, space) = knowledge_context().await;
    let t = Team::new(&server, space).await;
    let (tid, key, vid) = t.delivered_verdict("Drifted", &t.juno, "return").await;
    let args = task_args(&key, Some(&t.space), &vid, &["--json"]);
    let (mut child, mut keys, mut err) = asking(&server, &args).await;
    t.post(&t.harbor, &format!("tasks/{tid}/claim"), json!({}))
        .await;
    keys.write_all(b"y\n").unwrap();
    let mut last = String::new();
    while let Some(line) = err.next_line().await.unwrap() {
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
    assert_eq!(
        serde_json::from_str::<Value>(&last).unwrap()["code"],
        "request.preview_changed"
    );
    assert!(!t.voided(&key, &vid).await);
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
    let t = Team::new(&server, space).await;
    let (_, key, vid) = t.delivered_verdict("Ana only", &t.juno, "accept").await;
    let args = task_args(&key, Some(&t.space), &vid, &["--yes", "--json"]);
    assert_json_error(
        &server.run_as(SECOND_USERNAME, &args).await,
        4,
        "not_found.generic",
    );
    assert!(!t.voided(&key, &vid).await);
}

#[tokio::test]
async fn task_not_me_refuses_own_verdict() {
    let (server, space) = knowledge_context().await;
    let t = Team::new(&server, space).await;
    let owner = server.credentials();
    let (_, key, vid) = t.delivered_verdict("Own", &owner, "accept").await;
    let args = task_args(&key, Some(&t.space), &vid, &["--yes", "--json"]);
    assert_json_error(&server.run(&args).await, 2, "validation.failed");
    assert!(!t.voided(&key, &vid).await);
}

#[tokio::test]
async fn task_not_me_refuses_already_voided_verdict() {
    let (server, space) = knowledge_context().await;
    let t = Team::new(&server, space).await;
    let (_, key, vid) = t.delivered_verdict("Twice", &t.juno, "accept").await;
    let args = task_args(&key, Some(&t.space), &vid, &["--yes", "--json"]);
    assert_success(&server.run(&args).await);
    assert_json_error(&server.run(&args).await, 4, "not_found.generic");
    assert!(t.voided(&key, &vid).await);
}
