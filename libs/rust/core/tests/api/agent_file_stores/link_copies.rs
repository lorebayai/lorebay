use std::sync::Arc;

use lorebay_core::{
    AgentFileError, AgentFileLinkOutcome, AgentFileName, AgentFileStore, Caller, CreatedTask,
    EvidenceFor, FileAt, GoalCheck, GoalRead, GoalVerdict, LinkAddress, LinkText, NewAgentFile,
    NewAgentFileLink, NewAgentFileStore, NewFinding, NewGoalCheck, NewLinkCapture, PursuitTarget,
    TaskOutlineTextInput, add_finding, get_file_storage, get_goal, link_agent_file,
    list_space_files, list_space_files_ranked, list_task_files, parse_link_status_at,
    read_agent_file, read_space_file, read_task, read_task_outline_text, resolve_file_restore,
    set_goal, start_agent_file_store,
};

use super::support::{StoreFixture, put, report};
use super::{
    SPACE, finish_with_deliverables, indexed_search_state, live, member, search, uploaded_named,
    with_blob_stores, with_local_blob_stores,
};
use crate::goals;
use crate::helpers::{Gates, RefuseRead, file_short_link, page, target};

const DOC_URL: &str = "https://example.com/evidence-doc";
const OTHER_URL: &str = "https://example.com/second-doc";
const TAKEN_AT: &str = "2026-11-18T10:30:00Z";

async fn upload_capture(
    store: &StoreFixture,
    caller: &Caller,
    task: &CreatedTask,
    name: &str,
    bytes: &[u8],
) -> AgentFileStore {
    let file = NewAgentFile::builder()
        .file_name(AgentFileName::try_from(name.to_owned()).unwrap())
        .summary(Some("Evidence copy".to_owned().try_into().unwrap()))
        .capture(true)
        .build();
    let started = store
        .fixture
        .state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                &store.streams,
                caller,
                target(task),
                NewAgentFileStore {
                    file,
                    size: bytes.len() as u64,
                },
            )
            .await
        })
        .await
        .unwrap();
    put(store, task, &started, 0, bytes.to_vec()).await.unwrap();
    report(
        store,
        &store.fixture.state,
        task,
        &started,
        bytes.len() as u64,
    )
    .await
    .unwrap();
    started
}

async fn link_with_capture(
    store: &StoreFixture,
    task: &CreatedTask,
    address: &str,
    copy_id: &str,
) -> AgentFileLinkOutcome {
    try_link_with_capture(store, task, address, copy_id)
        .await
        .unwrap()
}

async fn try_link_with_capture(
    store: &StoreFixture,
    task: &CreatedTask,
    address: &str,
    copy_id: &str,
) -> Result<AgentFileLinkOutcome, AgentFileError> {
    let taken_at = parse_link_status_at(TAKEN_AT).unwrap();
    let input = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(address.to_owned()).unwrap())
        .title(Some(LinkText::try_from("Doc".to_owned()).unwrap()))
        .capture(Some(
            NewLinkCapture::builder()
                .file_id(copy_id.to_owned())
                .taken_at(taken_at)
                .build(),
        ))
        .build();
    store
        .fixture
        .state
        .run_write(async |write| {
            link_agent_file(write, &store.fixture.agent, target(task), input).await
        })
        .await
}

async fn record_plain_link(
    store: &StoreFixture,
    task: &CreatedTask,
    address: &str,
) -> AgentFileLinkOutcome {
    let input = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(address.to_owned()).unwrap())
        .build();
    store
        .fixture
        .state
        .run_write(async |write| {
            link_agent_file(write, &store.fixture.agent, target(task), input).await
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn link_copy_shows_on_reads_and_outline_without_listing() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Verify doc").await;
        let copy = upload_capture(store, &f.agent, &task, "page.txt", b"Captured page text").await;
        let outcome = link_with_capture(store, &task, DOC_URL, &copy.file_id).await;
        let capture = outcome
            .file
            .link
            .as_ref()
            .unwrap()
            .capture
            .as_ref()
            .unwrap();
        assert_eq!(capture.file_id, copy.file_id);
        assert_eq!(capture.key, copy.key);
        assert_eq!(capture.name, "page.txt");
        assert_eq!(capture.kind, "plain_text");
        assert_eq!(capture.version, 1);

        assert_link_and_copy_reads(store, &outcome, &copy).await;
        assert_copy_not_listed(store, &task, &outcome).await;
        assert_copy_not_in_outline_or_search(store, &task, &copy).await;
    })
    .await;
}

async fn assert_link_and_copy_reads(
    store: &StoreFixture,
    outcome: &AgentFileLinkOutcome,
    copy: &AgentFileStore,
) {
    let f = &store.fixture;
    let agent_read = read_agent_file(&f.state, &store.streams, &f.agent, &outcome.file.id, None)
        .await
        .unwrap();
    assert!(agent_read.text_cut.is_none());
    let detail = live(agent_read.detail);
    assert!(detail.file.file.text.is_none());
    let cap = detail.file.file.link.unwrap().capture.unwrap();
    assert_eq!(cap.taken_at, parse_link_status_at(TAKEN_AT).unwrap());
    assert_eq!(cap.text.as_deref(), Some("Captured page text"));

    let copy_read = read_agent_file(&f.state, &store.streams, &f.person, &copy.file_id, None)
        .await
        .unwrap();
    assert_eq!(
        live(copy_read.detail).file.file.text.as_deref(),
        Some("Captured page text")
    );

    let (outsider, _) = member(f, "outsider", &[]).await;
    for id in [&outcome.file.id, &copy.file_id] {
        let err = read_agent_file(&f.state, &store.streams, &outsider, id, None)
            .await
            .unwrap_err();
        assert!(matches!(err, AgentFileError::NotFound), "{err:?}");
    }
}

async fn assert_copy_not_listed(
    store: &StoreFixture,
    task: &CreatedTask,
    outcome: &AgentFileLinkOutcome,
) {
    let f = &store.fixture;
    let task_files = list_task_files(&f.state, &f.person, SPACE, task.task_id.expose(), page())
        .await
        .unwrap();
    assert_eq!(
        task_files
            .items
            .iter()
            .map(|i| i.file.id.as_str())
            .collect::<Vec<_>>(),
        [outcome.file.id.as_str()]
    );
    let space_files = list_space_files(&f.state, &f.person, SPACE, page(), Default::default())
        .await
        .unwrap();
    let listed: Vec<_> = space_files
        .items
        .iter()
        .flat_map(|g| g.files.iter().map(|i| i.file.id.as_str()))
        .collect();
    assert_eq!(listed, [outcome.file.id.as_str()]);
    let ranked = list_space_files_ranked(&f.state, &f.person, SPACE, page(), Default::default())
        .await
        .unwrap();
    assert_eq!(
        ranked
            .items
            .iter()
            .map(|i| i.file.file.id.as_str())
            .collect::<Vec<_>>(),
        [outcome.file.id.as_str()]
    );
    let task_read = read_task(&f.state, &f.person, SPACE, task.task_id.expose(), None)
        .await
        .unwrap();
    assert_eq!(
        task_read
            .files
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        [outcome.file.id.as_str()]
    );
}

async fn assert_copy_not_in_outline_or_search(
    store: &StoreFixture,
    task: &CreatedTask,
    copy: &AgentFileStore,
) {
    let f = &store.fixture;
    let outline = read_task_outline_text(
        &f.state,
        &f.person,
        target(task),
        TaskOutlineTextInput::builder().build(),
    )
    .await
    .unwrap();
    assert!(!outline.text.contains(&copy.key));
    assert!(
        outline.text.contains("copy as of Nov 18, 10:30 AM"),
        "{}",
        outline.text
    );
    let normal = uploaded_named(store, task, "normal.txt", b"Ordinary searchable text").await;
    let search_state = indexed_search_state(store, 1).await;
    let normal_hits = search(&search_state, &f.person, "Ordinary").await;
    assert_eq!(normal_hits.items.len(), 1);
    assert_eq!(normal_hits.items[0].files[0].file.file.id, normal.file_id);
    let hits = search(&search_state, &f.person, "Captured").await;
    assert!(hits.items.is_empty());
    let name_hits = search(&search_state, &f.person, "page.txt").await;
    assert!(name_hits.items.is_empty());
}

#[tokio::test]
async fn copy_with_secret_is_refused_and_leaves_link_unchanged() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Secret copy").await;
        let link = record_plain_link(store, &task, DOC_URL).await;
        let bad = NewAgentFile::builder()
            .file_name(AgentFileName::try_from("secret.txt".to_owned()).unwrap())
            .summary(Some("Secret copy".to_owned().try_into().unwrap()))
            .capture(true)
            .build();
        let secret = b"password=secret12";
        let started = f
            .state
            .run_write(async |write| {
                start_agent_file_store(
                    write,
                    &store.streams,
                    &f.agent,
                    target(&task),
                    NewAgentFileStore {
                        file: bad,
                        size: secret.len() as u64,
                    },
                )
                .await
            })
            .await
            .unwrap();
        put(store, &task, &started, 0, secret.to_vec())
            .await
            .unwrap();
        let err = report(store, &f.state, &task, &started, secret.len() as u64)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "file.secret_found");
        let read = read_space_file(
            &f.state,
            &store.streams,
            &f.person,
            FileAt {
                space: SPACE,
                file: &link.file.key,
            },
            None,
        )
        .await
        .unwrap();
        assert!(live(read.detail).file.file.link.unwrap().capture.is_none());
    })
    .await;
}

async fn setup_goal_and_finding(store: &StoreFixture, link_key: &str) {
    let f = &store.fixture;
    let mut goal = goals::input();
    goal.checks = vec![NewGoalCheck {
        wording: Some("Link check".into()),
        evidence_needed: None,
        kind: None,
        target: None,
        decider: None,
    }];
    f.state
        .run_write(async |write| set_goal(write, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    let short_a = file_short_link(&f.state, &f.person, link_key).await;
    f.state
        .run_write(async |write| {
            add_finding(
                write,
                &f.person,
                PursuitTarget {
                    path_space: Some(SPACE),
                    goal_id: "G-1",
                },
                "C-1",
                NewFinding {
                    verdict: Some(GoalVerdict::Pass),
                    evidence: Some(short_a),
                    wording_version: Some(1),
                    ..NewFinding::default()
                },
            )
            .await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn replacing_copy_keeps_copy_named_by_finding_and_frees_unbacked_copy() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Replace copies").await;
        let c1 = upload_capture(store, &f.agent, &task, "c1.txt", b"first").await;
        let c2 = upload_capture(store, &f.agent, &task, "c2.txt", b"second copy").await;
        let c3 = upload_capture(store, &f.agent, &task, "c3.txt", b"third").await;
        let c4 = upload_capture(store, &f.agent, &task, "c4.txt", b"fourth").await;

        let link_a = link_with_capture(store, &task, DOC_URL, &c1.file_id).await;
        link_with_capture(store, &task, OTHER_URL, &c3.file_id).await;
        setup_goal_and_finding(store, &link_a.file.key).await;

        link_with_capture(store, &task, DOC_URL, &c2.file_id).await;
        link_with_capture(store, &task, OTHER_URL, &c4.file_id).await;

        let kept = read_space_file(
            &f.state,
            &store.streams,
            &f.person,
            FileAt {
                space: SPACE,
                file: &c1.file_id,
            },
            None,
        )
        .await;
        assert!(kept.is_ok());

        let freed = read_space_file(
            &f.state,
            &store.streams,
            &f.person,
            FileAt {
                space: SPACE,
                file: &c3.file_id,
            },
            None,
        )
        .await;
        assert!(matches!(freed, Err(AgentFileError::NotFound)));

        let storage = get_file_storage(&f.state, &f.person, SPACE).await.unwrap();
        assert_eq!(storage.evidence, (5 + 11 + 6) as u64);
    })
    .await;
}

#[tokio::test]
async fn link_copy_refuses_invalid_targets_person_captures_and_restore() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task_a = f.task("Task A").await;
        let task_b = f.task("Task B").await;
        let normal = uploaded_named(store, &task_a, "normal.txt", b"normal").await;
        let copy_a = upload_capture(store, &f.agent, &task_a, "a.txt", b"copy a").await;
        let copy_b = upload_capture(store, &f.agent, &task_b, "b.txt", b"copy b").await;

        for bad_id in [&normal.file_id, &copy_b.file_id] {
            let err = try_link_with_capture(store, &task_a, DOC_URL, bad_id)
                .await
                .unwrap_err();
            assert_eq!(err.code(), "validation.failed");
        }
        assert_person_capture_and_restore_refused(store, &task_a, &copy_a).await;

        let task_c = f.task("Task C").await;
        let copy_c1 = upload_capture(store, &f.agent, &task_c, "c1.txt", b"c1").await;
        let copy_c2 = upload_capture(store, &f.agent, &task_c, "c2.txt", b"c2").await;
        link_with_capture(store, &task_c, DOC_URL, &copy_c1.file_id).await;
        let replaced = link_with_capture(store, &task_c, DOC_URL, &copy_c2.file_id).await;
        assert_eq!(
            replaced.file.link.unwrap().capture.unwrap().file_id,
            copy_c2.file_id
        );
    })
    .await;
}

async fn assert_person_capture_and_restore_refused(
    store: &StoreFixture,
    task: &CreatedTask,
    copy: &AgentFileStore,
) {
    let f = &store.fixture;
    let person_err = f
        .state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                &store.streams,
                &f.person,
                target(task),
                NewAgentFileStore {
                    file: NewAgentFile::builder()
                        .file_name(AgentFileName::try_from("p.txt".to_owned()).unwrap())
                        .capture(true)
                        .build(),
                    size: 4,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(person_err.code(), "task.agent_only");

    link_with_capture(store, task, DOC_URL, &copy.file_id).await;
    finish_with_deliverables(f, task).await;
    let restore_err = resolve_file_restore(
        &f.state,
        &f.person,
        FileAt {
            space: SPACE,
            file: &copy.file_id,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(restore_err, AgentFileError::NotTaskFile));
}

#[tokio::test]
async fn web_file_read_names_backed_goal_checks_without_leaking_to_hidden_readers_or_mcp() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Evidence checks").await;
        let c1 = upload_capture(store, &f.agent, &task, "c1.txt", b"link copy").await;
        let link = link_with_capture(store, &task, DOC_URL, &c1.file_id).await;
        let stored = uploaded_named(store, &task, "stored.txt", b"stored body").await;

        setup_two_check_goal_findings(store, &link.file.key, &stored.key).await;
        let goal = get_goal(&f.state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap();

        assert_backed_check(store, &f.state, &link.file.id, &goal, &goal.checks[0]).await;
        assert_backed_check(store, &f.state, &stored.file_id, &goal, &goal.checks[1]).await;
        assert_hidden_goal_omits_evidence(store, &[&link.file.id, &stored.file_id]).await;

        let mcp = read_agent_file(&f.state, &store.streams, &f.agent, &link.file.id, None)
            .await
            .unwrap();
        let json = serde_json::to_value(&mcp).unwrap();
        assert!(json.get("evidence_for").is_none(), "{json}");
    })
    .await;
}

async fn setup_two_check_goal_findings(store: &StoreFixture, link_key: &str, stored_key: &str) {
    let f = &store.fixture;
    let mut goal = goals::input();
    goal.checks = ["Link check", "Stored check"]
        .into_iter()
        .map(|wording| NewGoalCheck {
            wording: Some(wording.into()),
            evidence_needed: None,
            kind: None,
            target: None,
            decider: None,
        })
        .collect();
    f.state
        .run_write(async |write| set_goal(write, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    for (check, key) in [("C-1", link_key), ("C-2", stored_key)] {
        let short = file_short_link(&f.state, &f.person, key).await;
        f.state
            .run_write(async |write| {
                add_finding(
                    write,
                    &f.person,
                    PursuitTarget {
                        path_space: Some(SPACE),
                        goal_id: "G-1",
                    },
                    check,
                    NewFinding {
                        verdict: Some(GoalVerdict::Pass),
                        evidence: Some(short),
                        wording_version: Some(1),
                        ..NewFinding::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
    }
}

async fn assert_backed_check(
    store: &StoreFixture,
    state: &lorebay_core::LibraryState,
    file_id: &str,
    goal: &GoalRead,
    expected: &GoalCheck,
) {
    let read = read_space_file(
        state,
        &store.streams,
        &store.fixture.person,
        FileAt {
            space: SPACE,
            file: file_id,
        },
        None,
    )
    .await
    .unwrap();
    let evidence = live(read.detail).evidence_for;
    assert_eq!(evidence.len(), 1);
    assert_evidence_matches(&evidence[0], goal, expected);
}

fn assert_evidence_matches(entry: &EvidenceFor, goal: &GoalRead, expected: &GoalCheck) {
    assert_eq!(entry.goal.id, goal.goal.id);
    assert_eq!(entry.goal.key, goal.goal.key);
    assert_eq!(entry.goal.title, goal.goal.title);
    assert_eq!(entry.check.id, expected.id);
    assert_eq!(entry.check.key, expected.key);
    assert_eq!(
        serde_json::to_value(&entry.wording).unwrap(),
        serde_json::to_value(&expected.wording).unwrap()
    );
    assert_eq!(entry.state, expected.state);
    assert_eq!(entry.state_line, expected.state_line);
}

async fn assert_hidden_goal_omits_evidence(store: &StoreFixture, file_ids: &[&str]) {
    let f = &store.fixture;
    let hidden = f.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_goal",
            space_id: None,
        })),
        ..Gates::default()
    });
    for file_id in file_ids {
        let read = read_space_file(
            &hidden,
            &store.streams,
            &f.person,
            FileAt {
                space: SPACE,
                file: file_id,
            },
            None,
        )
        .await
        .unwrap();
        assert!(live(read.detail).evidence_for.is_empty());
    }
}
