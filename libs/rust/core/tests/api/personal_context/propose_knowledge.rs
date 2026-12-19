use lorebay_core::{
    ApprovePersonRequestOutcome, Caller, DeclineReason, DeletePersonalContextInput,
    DisplayNameChange, FORBIDDEN_PERSONAL_CONTEXT_SELECTORS, KnowledgeChanges, KnowledgeFilters,
    KnowledgeTarget, NewKnowledgeEntry, PersonRequestContent, PersonRequestError,
    PersonRequestRejection, PersonRequestSource, PersonRequestTarget, PersonalContextError,
    Position, ProposeKnowledgeFromPersonalContextInput, RemovalConfirmation, RemovedTextItem,
    RemovedTextKind, SetPersonalContextInput, SpaceRole, TaskTarget, VersionedKnowledgeTarget,
    authorize_personal_context_propose_repeat, change_knowledge_entry, change_space_member_role,
    create_knowledge_entry, create_task, delete_knowledge_entry, delete_personal_context,
    get_personal_context, list_knowledge, list_knowledge_versions,
    propose_knowledge_from_personal_context, read_events, read_knowledge_entry,
    read_person_request, reject_person_request, submit_person_requests, withdraw_person_request,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use uuid::Uuid;

use super::Harness;
use crate::helpers::{
    Fixture, Pc, SPACE, admit, org_member, page, rm_person, uid, with_postgres, with_sqlite,
};

async fn setup(fixture: &Fixture) -> (Harness, Caller) {
    fixture.space().await;
    let h = Harness::from(fixture, false);
    let (bob, _) = org_member(&h.state, &h.resolver, &h.person, "bob", &[SPACE]).await;
    (h, bob)
}

async fn save_doc(h: &Harness, caller: &Caller, text: &str) -> String {
    let rev = h.read(caller).await.unwrap().revision;
    let input = SetPersonalContextInput::builder()
        .revision(rev)
        .text(text.to_owned())
        .build();
    h.save(caller, input).await.unwrap().revision
}

fn share_input(
    rev: &str,
    (first, last): (i64, i64),
    (path, summary): (&str, &str),
    confirm: bool,
) -> ProposeKnowledgeFromPersonalContextInput {
    ProposeKnowledgeFromPersonalContextInput::builder()
        .revision(rev.to_owned())
        .first_line(first)
        .last_line(last)
        .path(path.to_owned())
        .summary(summary.to_owned())
        .confirm(confirm)
        .build()
}

async fn share(
    h: &Harness,
    caller: &Caller,
    input: ProposeKnowledgeFromPersonalContextInput,
) -> Result<lorebay_core::SubmittedPersonRequest, PersonalContextError> {
    h.state
        .run_write(async |w| propose_knowledge_from_personal_context(w, caller, SPACE, input).await)
        .await
}

async fn approve_req(
    h: &Harness,
    caller: &Caller,
    sub: &lorebay_core::SubmittedPersonRequest,
) -> lorebay_core::PersonRequest {
    let p = &sub.person_request.details.proposals[0];
    let out = h
        .state
        .run_write(async |w| {
            lorebay_core::approve_person_request(w, caller, SPACE, &p.id, p.hash.clone()).await
        })
        .await
        .unwrap();
    match out {
        ApprovePersonRequestOutcome::Done(req) => Some(*req),
        _ => None,
    }
    .unwrap()
}

async fn approve_err(
    h: &Harness,
    caller: &Caller,
    sub: &lorebay_core::SubmittedPersonRequest,
) -> lorebay_core::PersonRequestError {
    let p = &sub.person_request.details.proposals[0];
    h.state
        .run_write(async |w| {
            lorebay_core::approve_person_request(w, caller, SPACE, &p.id, p.hash.clone()).await
        })
        .await
        .unwrap_err()
}

async fn event_kinds(db: &DatabaseConnection, req_id: &str) -> Vec<String> {
    let req_uuid = uid(req_id);
    read_events(db, Position::START, 1_000)
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.refs.record.as_ref().is_some_and(|r| r.id == req_uuid))
        .map(|e| e.kind)
        .collect()
}

async fn assert_entry_and_version_mark(
    h: &Harness,
    actor: &Caller,
    path: &str,
    expected: Option<&str>,
) {
    let tgt = KnowledgeTarget::new(Some(path.into()), None).unwrap();
    assert_eq!(
        read_knowledge_entry(&h.state, actor, SPACE, tgt.clone())
            .await
            .unwrap()
            .approval_mark
            .as_deref(),
        expected
    );
    assert_eq!(
        list_knowledge_versions(&h.state, actor, SPACE, tgt, page())
            .await
            .unwrap()
            .items[0]
            .approval_mark
            .as_deref(),
        expected
    );
}

async fn submit_agent_creates(
    h: &Harness,
    agent: &Caller,
    source: PersonRequestSource<'_>,
    paths: &[&str],
) -> Vec<lorebay_core::SubmittedPersonRequest> {
    let contents = paths
        .iter()
        .map(|path| PersonRequestContent::Create {
            entry: NewKnowledgeEntry::new((*path).into(), None, "S".into(), "B".into()).unwrap(),
            rationale: Some("R".into()),
        })
        .collect();
    h.state
        .run_write(async |w| submit_person_requests(w, agent, source, contents).await)
        .await
        .unwrap()
}

async fn inject_legacy_personal_context_text(db: &DatabaseConnection, person_id: &str, text: &str) {
    let stmt = Query::update()
        .table(Alias::new("space_personal_context"))
        .value(Alias::new("text"), text)
        .and_where(Expr::col(Alias::new("person_id")).eq(uid(person_id)))
        .to_owned();
    db.execute(&stmt).await.unwrap();
}

#[tokio::test]
async fn propose_personal_context_preview_and_cancel() {
    with_sqlite(async |f, _| preview_and_cancel(f).await).await;
    with_postgres(preview_and_cancel).await;
}

async fn preview_and_cancel(fixture: &Fixture) {
    let (h, _) = setup(fixture).await;
    let rev = save_doc(&h, &h.person, "Line 1\n  Line 2\nLine 3\n").await;
    let err = share(
        &h,
        &h.person,
        share_input(&rev, (1, 3), ("guides/team-notes", "Sum <!-- h -->"), false),
    )
    .await
    .unwrap_err();
    let p = match &err {
        PersonalContextError::ShareConfirmRequired(p) => Some(p.as_ref()),
        _ => None,
    }
    .unwrap();
    assert_eq!(
        (&p.path, &p.name, &p.summary, &p.body),
        (
            &"guides/team-notes".into(),
            &"Team notes".into(),
            &"Sum ".into(),
            &"Line 1\n  Line 2\nLine 3".into()
        )
    );
    assert_eq!(
        p.audience,
        "Your party and people who can decide the change can review it when you send it. Everyone in Team can read it after approval."
    );
    assert_eq!(
        p.removed,
        vec![RemovedTextItem {
            count: 1,
            field: "summary",
            kind: RemovedTextKind::Hidden,
            line: 1
        }]
    );
    let events = read_events(&fixture.database, Position::START, 1_000)
        .await
        .unwrap();
    assert!(events.iter().all(|e| e.kind != "knowledge.proposed"));
    let k = list_knowledge(
        &h.state,
        &h.person,
        SPACE,
        page(),
        KnowledgeFilters::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(k.items.is_empty());
}

#[tokio::test]
async fn propose_personal_context_confirm_contributor_and_owner() {
    with_sqlite(async |f, _| confirm_contributor_and_owner(f).await).await;
    with_postgres(confirm_contributor_and_owner).await;
}

async fn confirm_contributor_and_owner(fixture: &Fixture) {
    let (h, bob) = setup(fixture).await;
    let bob_rev = save_doc(&h, &bob, "Bob line").await;
    let owner_rev = save_doc(&h, &h.person, "Owner line").await;
    let bob_sub = share(
        &h,
        &bob,
        share_input(&bob_rev, (1, 1), ("notes/bob", "Bob sum"), true),
    )
    .await
    .unwrap();
    let owner_sub = share(
        &h,
        &h.person,
        share_input(&owner_rev, (1, 1), ("notes/owner", "Owner sum"), true),
    )
    .await
    .unwrap();
    assert_eq!(
        bob_sub.person_request.details.status,
        lorebay_core::PersonRequestStatus::Pending
    );
    assert_eq!(
        owner_sub.person_request.details.status,
        lorebay_core::PersonRequestStatus::Pending
    );
    let k = list_knowledge(
        &h.state,
        &h.person,
        SPACE,
        page(),
        KnowledgeFilters::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(k.items.is_empty());
    assert_eq!(h.read(&bob).await.unwrap().revision, bob_rev);
    assert_eq!(h.read(&h.person).await.unwrap().revision, owner_rev);
    let json = serde_json::to_string(&owner_sub).unwrap();
    assert!(!json.contains("personal-context") && !json.contains("personal_context"));
}

#[tokio::test]
async fn propose_personal_context_approval_publishes_verbatim_lines() {
    with_sqlite(async |f, _| approval_publishes_verbatim(f).await).await;
    with_postgres(approval_publishes_verbatim).await;
}

async fn approval_publishes_verbatim(fixture: &Fixture) {
    let (h, bob) = setup(fixture).await;
    let rev = save_doc(
        &h,
        &bob,
        "Private top\n  Keep   spaces\nSecond shared\nPrivate tail",
    )
    .await;
    let sub = share(
        &h,
        &bob,
        share_input(&rev, (2, 3), ("notes/shared", "Shared"), true),
    )
    .await
    .unwrap();
    approve_req(&h, &h.person, &sub).await;
    let target = KnowledgeTarget::new(Some("notes/shared".into()), None).unwrap();
    let entry = read_knowledge_entry(&h.state, &bob, SPACE, target)
        .await
        .unwrap();
    assert_eq!(
        entry.content.as_deref(),
        Some("  Keep   spaces\nSecond shared")
    );
    assert_eq!(
        h.read(&bob).await.unwrap().text.as_deref(),
        Some("Private top\n  Keep   spaces\nSecond shared\nPrivate tail")
    );
}

#[tokio::test]
async fn propose_personal_context_copies_stay_independent_on_edits_and_removal() {
    with_sqlite(async |f, _| independent_on_edits_and_removal(f).await).await;
    with_postgres(independent_on_edits_and_removal).await;
}

async fn edit_then_delete_entry(h: &Harness, actor: &Caller, path: &str) {
    let tgt = KnowledgeTarget::new(Some(path.into()), None).unwrap();
    let chg = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some("Edited K".into()),
        None,
    )
    .unwrap();
    let v1 = VersionedKnowledgeTarget::new(tgt.clone(), 1).unwrap();
    h.state
        .run_write(async |w| change_knowledge_entry(w, actor, SPACE, v1, chg).await)
        .await
        .unwrap();
    let v2 = VersionedKnowledgeTarget::new(tgt, 2).unwrap();
    h.state
        .run_write(async |w| delete_knowledge_entry(w, actor, SPACE, v2).await)
        .await
        .unwrap();
}

async fn reject_and_withdraw(
    h: &Harness,
    owner: &Caller,
    author: &Caller,
    s2: &lorebay_core::SubmittedPersonRequest,
    s3: &lorebay_core::SubmittedPersonRequest,
) {
    let rej = PersonRequestRejection::new(
        s2.person_request.details.proposals[0].hash.clone(),
        Some(DeclineReason::NotNeeded),
        None,
        Some("No".into()),
    )
    .unwrap();
    h.state
        .run_write(async |w| reject_person_request(w, owner, SPACE, &s2.proposal_ids[0], rej).await)
        .await
        .unwrap();
    let w_tgt = PersonRequestTarget::Space {
        space: SPACE,
        request: &s3.person_request.details.id,
    };
    h.state
        .run_write(async |w| withdraw_person_request(w, author, w_tgt, None).await)
        .await
        .unwrap();
}

async fn independent_on_edits_and_removal(fixture: &Fixture) {
    let (h, bob) = setup(fixture).await;
    let r1 = save_doc(&h, &bob, "L1\nL2\nL3").await;
    let s1 = share(&h, &bob, share_input(&r1, (1, 1), ("notes/a", "A"), true))
        .await
        .unwrap();
    let s2 = share(&h, &bob, share_input(&r1, (2, 2), ("notes/b", "B"), true))
        .await
        .unwrap();
    let s3 = share(&h, &bob, share_input(&r1, (3, 3), ("notes/c", "C"), true))
        .await
        .unwrap();
    approve_req(&h, &h.person, &s1).await;
    edit_then_delete_entry(&h, &h.person, "notes/a").await;
    reject_and_withdraw(&h, &h.person, &bob, &s2, &s3).await;
    let bob_pc = h.read(&bob).await.unwrap();
    assert_eq!(bob_pc.text.as_deref(), Some("L1\nL2\nL3"));
    assert_eq!(bob_pc.revision, r1);
    let s4 = share(&h, &bob, share_input(&r1, (1, 1), ("notes/d", "D"), true))
        .await
        .unwrap();
    approve_req(&h, &h.person, &s4).await;
    let s5 = share(&h, &bob, share_input(&r1, (2, 2), ("notes/e", "E"), true))
        .await
        .unwrap();
    let r2 = save_doc(&h, &bob, "Edited private").await;
    let del = DeletePersonalContextInput::builder()
        .confirm(true)
        .revision(r2)
        .build();
    h.state
        .run_write(async |w| delete_personal_context(w, &bob, SPACE, del).await)
        .await
        .unwrap();
    assert_eq!(h.read(&bob).await.unwrap().text, None);
    let d = KnowledgeTarget::new(Some("notes/d".into()), None).unwrap();
    assert_eq!(
        read_knowledge_entry(&h.state, &h.person, SPACE, d)
            .await
            .unwrap()
            .content
            .as_deref(),
        Some("L1")
    );
    let req5 = read_person_request(&h.state, &h.person, SPACE, &s5.person_request.details.id)
        .await
        .unwrap();
    assert_eq!(req5.details.proposals[0].new_content.as_deref(), Some("L2"));
}

#[tokio::test]
async fn propose_personal_context_copies_stay_independent_on_erasure_and_departure() {
    with_sqlite(async |f, _| independent_on_erasure_and_departure(f).await).await;
    with_postgres(independent_on_erasure_and_departure).await;
}

async fn independent_on_erasure_and_departure(fixture: &Fixture) {
    let (h, bob) = setup(fixture).await;
    let (carol, carol_id) = org_member(&h.state, &h.resolver, &h.person, "carol", &[SPACE]).await;
    let bob_rev = save_doc(&h, &bob, "Bob shared").await;
    let carol_rev = save_doc(&h, &carol, "Carol shared").await;
    let bob_sub = share(
        &h,
        &bob,
        share_input(&bob_rev, (1, 1), ("notes/bob-left", "B"), true),
    )
    .await
    .unwrap();
    let carol_sub = share(
        &h,
        &carol,
        share_input(&carol_rev, (1, 1), ("notes/carol-erased", "C"), true),
    )
    .await
    .unwrap();
    approve_req(&h, &h.person, &bob_sub).await;
    Pc(&h.state, SPACE)
        .rm(&h.person, ("bob", None), RemovalConfirmation::Confirmed)
        .await
        .unwrap();
    rm_person(&h.state, &h.person.tenant_id, &carol_id)
        .await
        .unwrap();
    let bob_entry = read_knowledge_entry(
        &h.state,
        &h.person,
        SPACE,
        KnowledgeTarget::new(Some("notes/bob-left".into()), None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(bob_entry.content.as_deref(), Some("Bob shared"));
    let carol_req = read_person_request(
        &h.state,
        &h.person,
        SPACE,
        &carol_sub.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(
        carol_req.details.proposals[0].new_content.as_deref(),
        Some("Carol shared")
    );
}

#[tokio::test]
async fn propose_personal_context_line_ranges_trailing_lf_and_blank() {
    with_sqlite(async |f, _| line_ranges_trailing_lf_and_blank(f).await).await;
    with_postgres(line_ranges_trailing_lf_and_blank).await;
}

async fn line_ranges_trailing_lf_and_blank(fixture: &Fixture) {
    let (h, _) = setup(fixture).await;
    let empty_rev = h.read(&h.person).await.unwrap().revision;
    let empty_err = share(
        &h,
        &h.person,
        share_input(&empty_rev, (1, 1), ("notes/x", "S"), false),
    )
    .await
    .unwrap_err();
    assert_eq!(empty_err.to_string(), "There is no saved Personal context.");
    let stale_err = share(
        &h,
        &h.person,
        share_input(&Uuid::now_v7().to_string(), (1, 1), ("notes/x", "S"), false),
    )
    .await
    .unwrap_err();
    assert_eq!(stale_err.code(), "knowledge.context_changed");
    let rev = save_doc(&h, &h.person, "First\n   \nLast\n").await;
    for (first, last) in [(0, 1), (1, 4), (3, 2), (4, 4)] {
        let err = share(
            &h,
            &h.person,
            share_input(&rev, (first, last), ("notes/x", "S"), false),
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "Choose consecutive lines from 1 to 3.");
    }
    let blank_err = share(
        &h,
        &h.person,
        share_input(&rev, (2, 2), ("notes/x", "S"), false),
    )
    .await
    .unwrap_err();
    assert_eq!(blank_err.to_string(), "Choose at least one line with text.");
    let err = share(
        &h,
        &h.person,
        share_input(&rev, (1, 3), ("notes/x", "S"), false),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, PersonalContextError::ShareConfirmRequired(_)));
}

#[tokio::test]
async fn propose_personal_context_refuses_secrets_and_hidden_text() {
    with_sqlite(async |f, _| refuses_secrets_and_hidden_text(f).await).await;
    with_postgres(refuses_secrets_and_hidden_text).await;
}

async fn refuses_secrets_and_hidden_text(fixture: &Fixture) {
    let (h, _) = setup(fixture).await;
    let rev = save_doc(&h, &h.person, "Clean\nPlaceholder 2\nPlaceholder 3").await;
    let legacy = format!(
        "Clean\nkey=sk-{}\nhid\u{200b}\u{200c}e",
        "abcdefghijklmnop1234"
    );
    inject_legacy_personal_context_text(&fixture.database, &h.person.person_id, &legacy).await;
    let err = share(
        &h,
        &h.person,
        share_input(&rev, (2, 3), ("notes/sec", "Sec"), true),
    )
    .await
    .unwrap_err();
    let (field, detail, removed) = match err {
        PersonalContextError::Validation {
            field,
            detail,
            removed,
            ..
        } => Some((field, detail, removed)),
        _ => None,
    }
    .unwrap();
    assert_eq!(field, "body");
    assert_eq!(
        detail,
        "These lines need editing before you can share them. 1 secret detected on line 2. Rotate it. 2 hidden characters detected on line 3."
    );
    assert_eq!((removed.len(), removed[0].line, removed[1].line), (2, 2, 3));
    assert_eq!(
        h.read(&h.person).await.unwrap().text.as_deref(),
        Some(legacy.as_str())
    );
}

#[tokio::test]
async fn propose_personal_context_path_and_summary_refusals() {
    with_sqlite(async |f, _| path_and_summary_refusals(f).await).await;
    with_postgres(path_and_summary_refusals).await;
}

async fn path_and_summary_refusals(fixture: &Fixture) {
    let (h, _) = setup(fixture).await;
    for p in ["docs/live", "docs/removed"] {
        let e = NewKnowledgeEntry::new(p.into(), None, "S".into(), "B".into()).unwrap();
        h.state
            .run_write(async |w| create_knowledge_entry(w, &h.person, SPACE, e).await)
            .await
            .unwrap();
    }
    let del_t = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(Some("docs/removed".into()), None).unwrap(),
        1,
    )
    .unwrap();
    h.state
        .run_write(async |w| delete_knowledge_entry(w, &h.person, SPACE, del_t).await)
        .await
        .unwrap();
    let rev = save_doc(&h, &h.person, "Line 1").await;
    for bad_path in ["", "docs/live/sub"] {
        assert_eq!(
            share(
                &h,
                &h.person,
                share_input(&rev, (1, 1), (bad_path, "S"), false)
            )
            .await
            .unwrap_err()
            .to_string(),
            "Choose a valid new entry path outside existing entries."
        );
    }
    for taken in ["docs/live", "docs/removed"] {
        assert_eq!(
            share(
                &h,
                &h.person,
                share_input(&rev, (1, 1), (taken, "S"), false)
            )
            .await
            .unwrap_err()
            .code(),
            "knowledge.path_taken"
        );
    }
    let over = "x".repeat(121);
    for bad_sum in ["one\ntwo", &over, "\u{200b}"] {
        assert!(
            share(
                &h,
                &h.person,
                share_input(&rev, (1, 1), ("docs/new", bad_sum), false)
            )
            .await
            .unwrap_err()
            .to_string()
            .starts_with("Give a one-line summary of 1 to 120 characters.")
        );
    }
}

#[tokio::test]
async fn propose_personal_context_viewer_selectors_and_isolation() {
    with_sqlite(async |f, _| viewer_selectors_and_isolation(f).await).await;
    with_postgres(viewer_selectors_and_isolation).await;
}

const DISALLOWED_SHARE_KEYS: &[&str] = &[
    "body",
    "content",
    "attachments",
    "files",
    "rationale",
    "task",
    "task_id",
    "rule",
    "name",
    "entry",
    "entry_id",
    "target_path",
    "target_key",
];

async fn assert_rejected_selectors(
    h: &Harness,
    bob: &Caller,
    bob_rev: &str,
    keys: &[&str],
    msg: &str,
) {
    for key in keys {
        let mut input = share_input(bob_rev, (1, 1), ("notes/x", "S"), false);
        input.selectors = vec![(*key).to_owned()];
        assert_eq!(share(h, bob, input).await.unwrap_err().to_string(), msg);
    }
}

async fn viewer_selectors_and_isolation(fixture: &Fixture) {
    let (h, bob) = setup(fixture).await;
    let ana_rev = save_doc(&h, &h.person, "Ana private").await;
    let bob_rev = save_doc(&h, &bob, "Bob private").await;
    let iso_err = share(
        &h,
        &bob,
        share_input(&ana_rev, (1, 1), ("notes/x", "S"), false),
    )
    .await
    .unwrap_err();
    assert_eq!(iso_err.code(), "knowledge.context_changed");
    let space_sel: Vec<&str> = FORBIDDEN_PERSONAL_CONTEXT_SELECTORS
        .iter()
        .copied()
        .chain(["space", "space_id"])
        .collect();
    assert_rejected_selectors(
        &h,
        &bob,
        &bob_rev,
        &space_sel,
        "Choose a space. Personal context always belongs to you.",
    )
    .await;
    assert_rejected_selectors(
        &h,
        &bob,
        &bob_rev,
        DISALLOWED_SHARE_KEYS,
        "This field is not accepted.",
    )
    .await;
    change_space_member_role(&h.state, &h.person, SPACE, "bob", SpaceRole::Viewer)
        .await
        .unwrap();
    let v_err = share(
        &h,
        &bob,
        share_input(&bob_rev, (1, 1), ("notes/x", "S"), false),
    )
    .await
    .unwrap_err();
    assert_eq!(v_err.code(), "access.role_not_allowed");
    assert_eq!(
        get_personal_context(&h.state, &h.person, SPACE)
            .await
            .unwrap()
            .text
            .as_deref(),
        Some("Ana private")
    );
}

#[tokio::test]
async fn propose_personal_context_emits_dual_events_once() {
    with_sqlite(async |f, _| emits_dual_events_once(f).await).await;
    with_postgres(emits_dual_events_once).await;
}

async fn emits_dual_events_once(fixture: &Fixture) {
    let (h, _) = setup(fixture).await;
    let rev = save_doc(&h, &h.person, "Shared line").await;
    let _ = share(
        &h,
        &h.person,
        share_input(&rev, (1, 1), ("notes/ev", "Ev"), false),
    )
    .await;
    assert!(
        !read_events(&fixture.database, Position::START, 1_000)
            .await
            .unwrap()
            .iter()
            .any(|e| e.kind == "knowledge.proposed")
    );
    let sub = share(
        &h,
        &h.person,
        share_input(&rev, (1, 1), ("notes/ev", "Ev"), true),
    )
    .await
    .unwrap();
    assert_eq!(
        event_kinds(&fixture.database, &sub.person_request.details.id).await,
        ["knowledge.proposed", "request.created"]
    );
    let agent = fixture.agent_named(&h.person, "ev-bot").await;
    admit(&h.state, &agent, SPACE).await;
    let task = h
        .state
        .run_write(async |w| {
            create_task(w, &agent, SPACE, "T".to_owned().try_into().unwrap()).await
        })
        .await
        .unwrap();
    let tgt = TaskTarget {
        path_space: Some(SPACE),
        task_id: task.task_id.expose(),
    };
    let t1 = submit_agent_creates(&h, &agent, PersonRequestSource::Task(tgt), &["notes/t1"]).await;
    submit_agent_creates(&h, &agent, PersonRequestSource::Task(tgt), &["notes/t2"]).await;
    assert_eq!(
        event_kinds(&fixture.database, &t1[0].person_request.details.id).await,
        [
            "knowledge.proposed",
            "request.created",
            "knowledge.proposed"
        ]
    );
}

#[tokio::test]
async fn knowledge_own_party_marks_distinguish_person_and_agent() {
    with_sqlite(async |f, _| own_party_marks(f).await).await;
    with_postgres(own_party_marks).await;
}

async fn own_party_marks(fixture: &Fixture) {
    let (h, _) = setup(fixture).await;
    let rev = save_doc(&h, &h.person, "Shared").await;
    let p_sub = share(
        &h,
        &h.person,
        share_input(&rev, (1, 1), ("notes/p", "S"), true),
    )
    .await
    .unwrap();
    let p_app = approve_req(&h, &h.person, &p_sub).await;
    assert_eq!(
        p_app.details.proposals[0].approval_mark.as_deref(),
        Some("alice's own proposal")
    );
    assert_entry_and_version_mark(&h, &h.person, "notes/p", Some("alice's own proposal")).await;
    let agent = fixture.agent_named(&h.person, "mark-bot").await;
    admit(&h.state, &agent, SPACE).await;
    let a_subs = submit_agent_creates(
        &h,
        &agent,
        PersonRequestSource::Space(SPACE),
        &["notes/a1", "notes/a2"],
    )
    .await;
    let a_app = approve_req(&h, &h.person, &a_subs[0]).await;
    assert_eq!(
        a_app.details.proposals[0].approval_mark.as_deref(),
        Some("alice's own agent's work")
    );
    assert_eq!(a_app.details.proposals[1].approval_mark, None);
    assert_entry_and_version_mark(&h, &h.person, "notes/a1", Some("alice's own agent's work"))
        .await;
}

#[tokio::test]
async fn knowledge_own_party_contributor_refusal_person_vs_agent() {
    with_sqlite(async |f, _| contributor_refusal(f).await).await;
    with_postgres(contributor_refusal).await;
}

async fn contributor_refusal(fixture: &Fixture) {
    let (h, bob) = setup(fixture).await;
    let rev = save_doc(&h, &bob, "Bob shared").await;
    let p_sub = share(&h, &bob, share_input(&rev, (1, 1), ("notes/cp", "S"), true))
        .await
        .unwrap();
    let bob_bot = fixture.agent_named(&bob, "bob-bot").await;
    admit(&h.state, &bob_bot, SPACE).await;
    let a_sub = submit_agent_creates(
        &h,
        &bob_bot,
        PersonRequestSource::Space(SPACE),
        &["notes/ca"],
    )
    .await;
    let p_err = approve_err(&h, &bob, &p_sub).await;
    assert!(matches!(
        p_err,
        PersonRequestError::OwnParty {
            agent_proposed: false
        }
    ));
    assert_eq!(
        p_err.to_string(),
        "You proposed this, so an owner or admin approves it"
    );
    let a_err = approve_err(&h, &bob, &a_sub[0]).await;
    assert!(matches!(
        a_err,
        PersonRequestError::OwnParty {
            agent_proposed: true
        }
    ));
    assert_eq!(
        a_err.to_string(),
        "Your agent proposed this, so an owner or admin approves it"
    );
}

#[tokio::test]
async fn propose_personal_context_caller_kind_and_repeat_auth_table() {
    with_sqlite(async |f, _| caller_kind_and_repeat_auth(f).await).await;
    with_postgres(caller_kind_and_repeat_auth).await;
}

async fn caller_kind_and_repeat_auth(fixture: &Fixture) {
    let (h, _) = setup(fixture).await;
    let pat = Caller {
        person_sign_in_id: Some("pat-sign-in".into()),
        ..h.person.clone()
    };
    let shared = Caller {
        agent_sign_in_id: Some("shared-sign-in".into()),
        ..h.agent.clone()
    };
    for (caller, code, msg) in [
        (&pat, "token.personal_context_not_allowed", None),
        (&shared, "agent_sign_in.audience_not_allowed", None),
        (
            &h.agent,
            "caller.person_only",
            Some("Only alice can send lines to Knowledge."),
        ),
    ] {
        let w_err = share(
            &h,
            caller,
            share_input("1", (1, 1), ("notes/k", "S"), false),
        )
        .await
        .unwrap_err();
        assert_eq!(w_err.code(), code);
        if let Some(msg) = msg {
            assert_eq!(w_err.to_string(), msg);
        }
        let r_err = authorize_personal_context_propose_repeat(&h.state, caller, SPACE)
            .await
            .unwrap_err();
        assert_eq!(r_err.code(), code);
        if let Some(msg) = msg {
            assert_eq!(r_err.to_string(), msg);
        }
    }
}
