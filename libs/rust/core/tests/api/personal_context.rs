use std::env;
use std::error::Error;
use std::sync::Arc;

use lorebay_core::{
    AGENT_WRITE_LIMIT, CallTarget, Caller, DeletePersonalContextInput,
    FORBIDDEN_PERSONAL_CONTEXT_SELECTORS, IneligibleReason, LibraryState,
    PERSONAL_CONTEXT_DISCLOSURE, PERSONAL_CONTEXT_MAX_CHARACTERS, PersonDetails,
    PersonalContextAccess, PersonalContextAgentWriter, PersonalContextError,
    PersonalContextTextError, PersonalContextVendor, PersonalContextWriter, Position,
    RemovedTextItem, RemovedTextKind, SetPersonalContextInput, SpaceRole, WriteOperation,
    add_person, add_space_member, authorize_repeat, delete_personal_context, get_personal_context,
    get_personal_context_with_selectors, read_events, set_personal_context,
    validate_personal_context_selectors,
};
use lorebay_http::DatabaseRateLimitStore;
use lorebay_types::SystemClock;
use serde_json::{Value, to_value};
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, Records, SPACE, TestCallerResolver, admit_agent, with_postgres, with_sqlite,
};

struct Harness {
    agent: Caller,
    agent_id: Uuid,
    person: Caller,
    records: Records,
    resolver: Arc<TestCallerResolver>,
    state: LibraryState,
}

impl Harness {
    fn from(fixture: &Fixture, use_db_limits: bool) -> Self {
        let resolver = Arc::new(TestCallerResolver::default());
        resolver.set_access("person-sign-in", PersonalContextAccess::Person);
        resolver.set_access("tool-sign-in", PersonalContextAccess::PersonalTool);
        resolver.set_access(
            "pat-sign-in",
            PersonalContextAccess::Ineligible(IneligibleReason::PersonalToken),
        );
        resolver.set_access(
            "shared-sign-in",
            PersonalContextAccess::Ineligible(IneligibleReason::AgentAudience),
        );
        let agent_id = Uuid::parse_str(&fixture.agent.agent.as_ref().unwrap().id).unwrap();
        resolver.set_agent_writer(
            agent_id,
            PersonalContextAgentWriter::builder()
                .name("research")
                .sponsor_id(fixture.person.person_id.clone())
                .vendor(
                    PersonalContextVendor::builder()
                        .code(Some("claude".to_owned()))
                        .name("Claude")
                        .build(),
                )
                .build(),
        );
        let records = Records::default();
        let rate_limits = use_db_limits.then(|| {
            Arc::new(DatabaseRateLimitStore::new(
                fixture.runtime.clone(),
                Arc::new(SystemClock),
            )) as Arc<dyn lorebay_http::RateLimitStore>
        });
        let state = fixture.state_with(Gates {
            caller: Some(resolver.clone()),
            personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
            rate_limits,
            records: Some(records.clone()),
            ..Gates::default()
        });
        Self {
            agent: Caller {
                agent_sign_in_id: Some("tool-sign-in".into()),
                ..fixture.agent.clone()
            },
            agent_id,
            person: Caller {
                person_sign_in_id: Some("person-sign-in".into()),
                ..fixture.person.clone()
            },
            records,
            resolver,
            state,
        }
    }

    async fn read(
        &self,
        caller: &Caller,
    ) -> Result<lorebay_core::GetPersonalContextResult, PersonalContextError> {
        get_personal_context(&self.state, caller, SPACE).await
    }

    async fn save(
        &self,
        caller: &Caller,
        input: SetPersonalContextInput,
    ) -> Result<lorebay_core::SetPersonalContextResult, PersonalContextError> {
        self.state
            .run_write(async |write| set_personal_context(write, caller, SPACE, input).await)
            .await
    }

    async fn erase(
        &self,
        caller: &Caller,
        input: DeletePersonalContextInput,
    ) -> Result<lorebay_core::DeletePersonalContextResult, PersonalContextError> {
        self.state
            .run_write(async |write| delete_personal_context(write, caller, SPACE, input).await)
            .await
    }
}

#[tokio::test]
async fn personal_context_reads_saves_sanitizes_and_deletes() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |fixture, _| lifecycle(fixture).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(lifecycle).await;
    }
}

#[tokio::test]
async fn personal_context_refuses_ineligible_callers_and_checks_repeats() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |fixture, _| refusals(fixture).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(refusals).await;
    }
}

async fn lifecycle(fixture: &Fixture) {
    fixture.space().await;
    let h = Harness::from(fixture, true);
    assert_empty_reads_and_missing_identity(fixture, &h).await;
    let first_rev = assert_multiline_save_and_limits(fixture, &h).await;
    let saved_rev = assert_validation_and_stale(&h, &first_rev).await;
    let (latest_rev, latest_text) =
        assert_noop_savepoint_and_fallback(fixture, &h, &saved_rev).await;
    assert_overwrite_and_missing_journal(fixture, &h, &latest_rev, &latest_text).await;
    assert_delete_and_zero_events(fixture, &h).await;
}

async fn assert_empty_reads_and_missing_identity(fixture: &Fixture, h: &Harness) {
    let missing = get_personal_context(&fixture.state, &h.person, SPACE)
        .await
        .unwrap_err();
    assert_eq!(missing.code(), "not_found.generic");
    let person_empty = h.read(&h.person).await.unwrap();
    assert_eq!(person_empty.text, None);
    assert_eq!(person_empty.proposals, Some(vec![]));
    assert_eq!(person_empty.disclosure, PERSONAL_CONTEXT_DISCLOSURE);
    assert!(Uuid::parse_str(&person_empty.revision).is_ok());

    let agent_empty = h.read(&h.agent).await.unwrap();
    assert_eq!(agent_empty.revision, person_empty.revision);
    assert_eq!(agent_empty.proposals, None);
    assert!(to_value(&agent_empty).unwrap().get("proposals").is_none());
}

const MULTILINE_INPUT: &str = concat!(
    "Keep line 1\r\n",
    "-----BEGIN PRIVATE KEY-----\r",
    "material-never-echoed\n",
    "-----END PRIVATE KEY-----\r\n",
    "<!-- hidden\nsk_live_0123456789abcdef -->\n",
    "password =\nmysecretvalue123\n",
    "Tail\u{200B}\u{202E}"
);

async fn assert_multiline_save_and_limits(fixture: &Fixture, h: &Harness) -> String {
    let initial = h.read(&h.person).await.unwrap();
    let saved = h
        .save(
            &h.agent,
            SetPersonalContextInput::builder()
                .revision(initial.revision.clone())
                .text(MULTILINE_INPUT)
                .build(),
        )
        .await
        .unwrap();
    assert!(saved.changed);
    assert_ne!(saved.revision, initial.revision);
    assert_eq!(saved.erasure_entry_id, None);
    assert_eq!(saved.approved_by, None);
    assert_eq!(saved.outcome, "done");
    assert_multiline_removed_and_writer(h, &saved.removed, &saved.writer);
    assert_multiline_readback(fixture, h).await;
    assert_length_edges(h, &saved.revision).await;
    saved.revision
}

fn assert_multiline_removed_and_writer(
    h: &Harness,
    removed: &[RemovedTextItem],
    writer: &PersonalContextWriter,
) {
    assert_eq!(
        removed,
        vec![
            RemovedTextItem {
                count: 1,
                field: "text",
                kind: RemovedTextKind::Secret,
                line: 2
            },
            RemovedTextItem {
                count: 1,
                field: "text",
                kind: RemovedTextKind::Hidden,
                line: 5
            },
            RemovedTextItem {
                count: 1,
                field: "text",
                kind: RemovedTextKind::Secret,
                line: 6
            },
            RemovedTextItem {
                count: 1,
                field: "text",
                kind: RemovedTextKind::Secret,
                line: 8
            },
            RemovedTextItem {
                count: 2,
                field: "text",
                kind: RemovedTextKind::Hidden,
                line: 9
            },
        ]
    );
    assert_eq!(
        writer,
        &PersonalContextWriter::Agent {
            id: h.agent_id.to_string(),
            name: "research".to_owned(),
            sponsor_id: h.person.person_id.clone(),
            vendor: PersonalContextVendor::builder()
                .code(Some("claude".to_owned()))
                .name("Claude")
                .build(),
        }
    );
}

async fn assert_multiline_readback(fixture: &Fixture, h: &Harness) {
    let fetched = h.read(&h.person).await.unwrap();
    let body = fetched.text.as_deref().unwrap();
    assert_eq!(
        body,
        "Keep line 1\n[secret removed by Lorebay]\n\npassword =\n[secret removed by Lorebay]\nTail"
    );
    assert!(!body.contains('\r'));
    for secret in [
        "material-never-echoed",
        "sk_live_0123456789abcdef",
        "mysecretvalue123",
    ] {
        assert!(!body.contains(secret));
    }
    assert_eq!(fixture.personal_context_erasure.entries().len(), 0);
}

async fn assert_length_edges(h: &Harness, rev: &str) {
    let at_limit = "x".repeat(PERSONAL_CONTEXT_MAX_CHARACTERS);
    let too_long = "x".repeat(PERSONAL_CONTEXT_MAX_CHARACTERS + 1);
    let ok_save = h
        .save(
            &h.agent,
            SetPersonalContextInput::builder()
                .revision(rev.to_owned())
                .text(at_limit)
                .build(),
        )
        .await
        .unwrap();
    let over = h
        .save(
            &h.person,
            SetPersonalContextInput::builder()
                .revision(ok_save.revision.clone())
                .text(too_long)
                .build(),
        )
        .await
        .unwrap_err();
    assert_eq!(over.code(), "validation.failed");
    assert_eq!(
        over.to_string(),
        "Personal context is 2,001 characters. The limit is 2,000."
    );

    let expanded = format!("{}\nAKIAIOSFODNN7EXAMPLE", "a".repeat(1_985));
    let expanded_err = h
        .save(
            &h.person,
            SetPersonalContextInput::builder()
                .revision(ok_save.revision.clone())
                .text(expanded)
                .build(),
        )
        .await
        .unwrap_err();
    let msg = expanded_err.to_string();
    assert_eq!(
        msg,
        "Personal context is 2,013 characters. The limit is 2,000. 1 secret removed from Personal context on line 2. Rotate it."
    );
    assert!(!msg.contains("AKIAIOSFODNN7EXAMPLE"));
    assert!(
        matches!(expanded_err, PersonalContextError::Validation { ref removed, .. } if removed.len() == 1)
    );
    h.save(
        &h.agent,
        SetPersonalContextInput::builder()
            .revision(ok_save.revision)
            .text("Line A\nLine B")
            .build(),
    )
    .await
    .unwrap();
}

async fn assert_validation_and_stale(h: &Harness, _prev_rev: &str) -> String {
    let current = h.read(&h.agent).await.unwrap();
    for (bad_text, expected) in [
        ("bad\0text", "Remove the null character."),
        ("  \n\t ", "Enter some text."),
        (
            "<!-- empty -->",
            "Enter some text. 1 hidden character removed on line 1.",
        ),
    ] {
        let err = h
            .save(
                &h.person,
                SetPersonalContextInput::builder()
                    .revision(current.revision.clone())
                    .text(bad_text)
                    .build(),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "validation.failed");
        assert_eq!(err.to_string(), expected);
    }
    assert_selector_validation(h, &current.revision).await;
    assert_revision_and_proposal_conflicts(h).await;
    current.revision
}

async fn assert_selector_validation(h: &Harness, expected_revision: &str) {
    for key in FORBIDDEN_PERSONAL_CONTEXT_SELECTORS {
        assert_eq!(
            validate_personal_context_selectors([key])
                .unwrap_err()
                .to_string(),
            "Choose a space. Personal context always belongs to you."
        );
        let err =
            get_personal_context_with_selectors(&h.state, &h.person, SPACE, &[key.to_owned()])
                .await
                .unwrap_err();
        assert_eq!(err.code(), "validation.failed");
    }
    let ignored =
        get_personal_context_with_selectors(&h.state, &h.person, SPACE, &["unknown".into()])
            .await
            .unwrap();
    assert_eq!(ignored.revision, expected_revision);
}

async fn assert_revision_and_proposal_conflicts(h: &Harness) {
    let missing_rev = h
        .save(
            &h.person,
            SetPersonalContextInput::builder().text("hi").build(),
        )
        .await
        .unwrap_err();
    assert_eq!(missing_rev.to_string(), "Read your Personal context first.");

    let proposal_before_409 = h
        .save(
            &h.person,
            SetPersonalContextInput::builder()
                .revision(Uuid::now_v7().to_string())
                .proposal_id(Uuid::now_v7().to_string())
                .text("hi")
                .build(),
        )
        .await
        .unwrap_err();
    assert_eq!(proposal_before_409.code(), "validation.failed");
    assert!(
        proposal_before_409
            .to_string()
            .starts_with("Save the exact suggestion you showed ")
    );
    assert_proposal_and_error_contracts(h).await;

    let stale = h
        .save(
            &h.person,
            SetPersonalContextInput::builder()
                .revision(Uuid::now_v7().to_string())
                .text("hi")
                .build(),
        )
        .await
        .unwrap_err();
    assert_eq!(stale.code(), "knowledge.context_changed");
    assert_eq!(
        stale.to_string(),
        "Your Personal context changed. Read it again before continuing."
    );
}

async fn assert_proposal_and_error_contracts(h: &Harness) {
    let current = h.read(&h.agent).await.unwrap();
    let missing_proposal = h
        .save(
            &h.agent,
            SetPersonalContextInput::builder()
                .revision(current.revision)
                .proposal_id(Uuid::now_v7().to_string())
                .text("hi")
                .build(),
        )
        .await
        .unwrap_err();
    let proposal_problem = missing_proposal.problem().unwrap();
    assert_eq!(proposal_problem.code.code, "not_found.generic");
    assert_eq!(proposal_problem.code.status, 404);
    assert_eq!(
        proposal_problem.detail,
        "This private proposal doesn't exist or you don't have access."
    );
    let held_problem = PersonalContextError::Held {
        detail: "Space is held.".to_owned(),
        reason: "quota".to_owned(),
    }
    .problem()
    .unwrap();
    assert_eq!(held_problem.code.code, "space.held");
    assert_eq!(held_problem.code.status, 409);
    assert_eq!(held_problem.detail, "Space is held.");
    let text_err: &dyn Error = &PersonalContextTextError::NulByte;
    assert_eq!(text_err.to_string(), "Remove the null character.");
}

async fn assert_noop_savepoint_and_fallback(
    fixture: &Fixture,
    h: &Harness,
    rev: &str,
) -> (String, String) {
    let current = h.read(&h.agent).await.unwrap();
    assert_eq!(current.revision, rev);
    let journal_before = fixture.personal_context_erasure.entries().len();
    for _ in 0..=AGENT_WRITE_LIMIT {
        let noop = h
            .save(
                &h.agent,
                SetPersonalContextInput::builder()
                    .revision(current.revision.clone())
                    .text("Line A\r\nLine B")
                    .build(),
            )
            .await
            .unwrap();
        assert!(!noop.changed);
        assert_eq!(noop.revision, current.revision);
        assert_eq!(noop.updated_at, current.updated_at.unwrap());
        assert_eq!(noop.writer, current.writer.clone().unwrap());
        assert_eq!(noop.erasure_entry_id, None);
        assert_eq!(
            to_value(&noop).unwrap().get("removed"),
            Some(&Value::Array(vec![]))
        );
    }
    assert_eq!(
        fixture.personal_context_erasure.entries().len(),
        journal_before
    );
    let (latest_rev, latest_text) =
        assert_exhausted_db_quota_noop(fixture, h, current.revision, "Line A\nLine B".to_owned())
            .await;
    let (final_rev, final_text) = assert_memory_noop_limit(fixture, latest_rev, latest_text).await;
    assert_fallback_writer_attribution(fixture, h).await;
    (final_rev, final_text)
}

async fn assert_exhausted_db_quota_noop(
    fixture: &Fixture,
    h: &Harness,
    mut latest_rev: String,
    mut latest_text: String,
) -> (String, String) {
    for step in 3..AGENT_WRITE_LIMIT {
        latest_text = format!("Line A\nDB quota {step}");
        let saved = h
            .save(
                &h.agent,
                SetPersonalContextInput::builder()
                    .revision(latest_rev)
                    .text(latest_text.clone())
                    .build(),
            )
            .await
            .unwrap();
        assert!(saved.changed);
        latest_rev = saved.revision;
    }
    let db_limited = h
        .save(
            &h.agent,
            SetPersonalContextInput::builder()
                .revision(latest_rev.clone())
                .text("Over DB quota")
                .build(),
        )
        .await
        .unwrap_err();
    assert_eq!(db_limited.code(), "agent.too_many_writes");
    let journal_before_exhausted_noop = fixture.personal_context_erasure.entries().len();
    let db_noop = h
        .save(
            &h.agent,
            SetPersonalContextInput::builder()
                .revision(latest_rev.clone())
                .text(latest_text.replace('\n', "\r\n"))
                .build(),
        )
        .await
        .unwrap();
    assert!(!db_noop.changed);
    assert_eq!(db_noop.revision, latest_rev);
    assert_eq!(
        fixture.personal_context_erasure.entries().len(),
        journal_before_exhausted_noop
    );
    (latest_rev, latest_text)
}

async fn assert_memory_noop_limit(
    fixture: &Fixture,
    mut rev: String,
    mut text: String,
) -> (String, String) {
    let mem_h = Harness::from(fixture, false);
    for _ in 0..=AGENT_WRITE_LIMIT {
        assert!(
            !mem_h
                .save(
                    &mem_h.agent,
                    SetPersonalContextInput::builder()
                        .revision(rev.clone())
                        .text(text.clone())
                        .build()
                )
                .await
                .unwrap()
                .changed
        );
    }
    for step in 0..AGENT_WRITE_LIMIT {
        text = format!("Line A\nMem quota {step}");
        let saved = mem_h
            .save(
                &mem_h.agent,
                SetPersonalContextInput::builder()
                    .revision(rev)
                    .text(text.clone())
                    .build(),
            )
            .await
            .unwrap();
        assert!(saved.changed);
        rev = saved.revision;
    }
    let mem_limited = mem_h
        .save(
            &mem_h.agent,
            SetPersonalContextInput::builder()
                .revision(rev.clone())
                .text("Over memory quota")
                .build(),
        )
        .await
        .unwrap_err();
    assert_eq!(mem_limited.code(), "agent.too_many_writes");
    let mem_noop = mem_h
        .save(
            &mem_h.agent,
            SetPersonalContextInput::builder()
                .revision(rev.clone())
                .text(text.clone())
                .build(),
        )
        .await
        .unwrap();
    assert!(!mem_noop.changed);
    assert_eq!(mem_noop.revision, rev);
    (rev, text)
}

async fn assert_fallback_writer_attribution(fixture: &Fixture, h: &Harness) {
    let no_writer_resolver = Arc::new(TestCallerResolver::default());
    no_writer_resolver.set_access("person-sign-in", PersonalContextAccess::Person);
    let fallback_state = fixture.state_with(Gates {
        caller: Some(no_writer_resolver),
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        ..Gates::default()
    });
    let fallback = get_personal_context(&fallback_state, &h.person, SPACE)
        .await
        .unwrap();
    assert_eq!(
        fallback.writer,
        Some(PersonalContextWriter::Agent {
            id: h.agent_id.to_string(),
            name: "research".to_owned(),
            sponsor_id: h.person.person_id.clone(),
            vendor: PersonalContextVendor::builder()
                .code(None)
                .name("research")
                .build(),
        })
    );
}

async fn assert_overwrite_and_missing_journal(
    fixture: &Fixture,
    h: &Harness,
    rev: &str,
    expected_text: &str,
) {
    let no_journal = fixture.state_with(Gates {
        caller: Some(h.resolver.clone()),
        personal_context_erasure: None,
        ..Gates::default()
    });
    let err = no_journal
        .run_write(async |w| {
            set_personal_context(
                w,
                &h.person,
                SPACE,
                SetPersonalContextInput::builder()
                    .revision(rev.to_owned())
                    .text("Updated")
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(err.code(), "server.internal");
    assert_eq!(
        h.read(&h.person).await.unwrap().text.as_deref(),
        Some(expected_text)
    );

    let updated = h
        .save(
            &h.person,
            SetPersonalContextInput::builder()
                .revision(rev.to_owned())
                .text("Updated")
                .build(),
        )
        .await
        .unwrap();
    assert!(updated.changed);
    assert!(updated.erasure_entry_id.is_some());
    assert!(matches!(
        updated.writer,
        PersonalContextWriter::Person { .. }
    ));
    assert!(
        fixture
            .personal_context_erasure
            .entries()
            .iter()
            .any(|entry| entry.entry_id == updated.erasure_entry_id.unwrap())
    );
}

async fn assert_delete_and_zero_events(fixture: &Fixture, h: &Harness) {
    let rev = h.read(&h.person).await.unwrap().revision;
    let unconfirmed = h
        .erase(
            &h.person,
            DeletePersonalContextInput::builder()
                .revision(rev.clone())
                .build(),
        )
        .await
        .unwrap_err();
    let problem = unconfirmed.problem().unwrap();
    assert_eq!(problem.code.code, "validation.failed");
    assert_eq!(problem.detail, "Review the deletion before continuing.");
    let preview = to_value(problem.preview.unwrap()).unwrap();
    assert_eq!(preview[0]["space"], "Team");
    assert_eq!(
        preview[0]["effect"],
        "Delete your Personal context and discard any pending proposal in Team? Changes already sent to Knowledge stay there."
    );

    let deleted = h
        .erase(
            &h.person,
            DeletePersonalContextInput::builder()
                .revision(rev)
                .confirm(true)
                .build(),
        )
        .await
        .unwrap();
    assert!(
        fixture
            .personal_context_erasure
            .entries()
            .iter()
            .any(|entry| entry.entry_id == deleted.erasure_entry_id)
    );
    let after = h.read(&h.person).await.unwrap();
    assert_eq!(after.revision, deleted.revision);
    assert_eq!(after.text, None);
    assert_stale_delete_and_zero_events(fixture, h, &after.revision).await;
}

async fn assert_stale_delete_and_zero_events(fixture: &Fixture, h: &Harness, empty_rev: &str) {
    let stale_del = h
        .erase(
            &h.person,
            DeletePersonalContextInput::builder()
                .revision(Uuid::now_v7().to_string())
                .confirm(true)
                .build(),
        )
        .await
        .unwrap_err();
    assert_eq!(stale_del.code(), "knowledge.context_changed");
    let empty_del = h
        .erase(
            &h.person,
            DeletePersonalContextInput::builder()
                .revision(empty_rev.to_owned())
                .confirm(true)
                .build(),
        )
        .await
        .unwrap_err();
    assert_eq!(empty_del.to_string(), "There is no saved Personal context.");

    assert!(h.records.lock().unwrap().iter().all(Vec::is_empty));
    let events = read_events(&fixture.database, Position::START, 1_000)
        .await
        .unwrap();
    assert!(
        events
            .into_iter()
            .all(|e| !e.operation.contains("PersonalContext"))
    );
}

async fn refusals(fixture: &Fixture) {
    fixture.space().await;
    let h = Harness::from(fixture, false);
    let rev = h.read(&h.person).await.unwrap().revision;
    let pat = Caller {
        person_sign_in_id: Some("pat-sign-in".into()),
        ..h.person.clone()
    };
    let shared = Caller {
        agent_sign_in_id: Some("shared-sign-in".into()),
        ..h.agent.clone()
    };

    assert_eq!(
        h.read(&pat).await.unwrap_err().code(),
        "token.personal_context_not_allowed"
    );
    assert_eq!(
        h.read(&shared).await.unwrap_err().code(),
        "agent_sign_in.audience_not_allowed"
    );
    assert_eq!(
        h.erase(
            &shared,
            DeletePersonalContextInput::builder()
                .revision(rev.clone())
                .confirm(true)
                .build()
        )
        .await
        .unwrap_err()
        .code(),
        "agent_sign_in.audience_not_allowed"
    );
    let agent_del = h
        .erase(
            &h.agent,
            DeletePersonalContextInput::builder()
                .revision(rev.clone())
                .confirm(true)
                .build(),
        )
        .await
        .unwrap_err();
    assert_eq!(agent_del.code(), "caller.person_only");
    assert_eq!(
        agent_del.to_string(),
        "Only alice can delete Personal context."
    );

    assert_viewer_and_repeat_refusals(fixture, &h, &pat, &shared, &rev).await;
}

async fn assert_viewer_and_repeat_refusals(
    fixture: &Fixture,
    h: &Harness,
    pat: &Caller,
    shared: &Caller,
    rev: &str,
) {
    let (viewer, viewer_tool) = setup_viewer_and_tool(fixture, h).await;
    assert_viewer_read_only(h, &viewer, &viewer_tool, rev).await;
    assert_repeat_authorization_matrix(h, pat, shared).await;
    let outsider = Caller {
        person_id: Uuid::now_v7().to_string(),
        ..h.person.clone()
    };
    assert_eq!(
        h.read(&outsider).await.unwrap_err().code(),
        "not_found.generic"
    );
}

async fn setup_viewer_and_tool(fixture: &Fixture, h: &Harness) -> (Caller, Caller) {
    let viewer_id = Uuid::now_v7().to_string();
    h.state
        .run_write(async |w| {
            add_person(
                w,
                &fixture.person.tenant_id,
                fixture.person.tenant_kind,
                &viewer_id,
                PersonDetails::new("bob".to_owned(), "Bob".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(&h.state, &fixture.person, SPACE, "bob", SpaceRole::Viewer)
        .await
        .unwrap();
    let mut viewer = h.person.clone();
    viewer.person_id = viewer_id;
    let viewer_agent = fixture.agent_named(&viewer, "bob-tool").await;
    h.state
        .run_write(async |w| admit_agent(w, &viewer_agent, SPACE).await)
        .await
        .unwrap();
    let viewer_tool = Caller {
        agent_sign_in_id: Some("tool-sign-in".into()),
        ..viewer_agent
    };
    (viewer, viewer_tool)
}

async fn assert_viewer_read_only(h: &Harness, viewer: &Caller, viewer_tool: &Caller, rev: &str) {
    assert!(h.read(viewer).await.is_ok());
    assert!(h.read(viewer_tool).await.is_ok());
    for caller in [viewer, viewer_tool] {
        let err = h
            .save(
                caller,
                SetPersonalContextInput::builder()
                    .revision(rev.to_owned())
                    .text("nope")
                    .build(),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "access.role_not_allowed");
        assert_eq!(
            err.to_string(),
            "Viewer in Team · set by Team. You can only read Personal context."
        );
        let repeat = authorize_repeat(
            &h.state,
            caller,
            WriteOperation::SetPersonalContext,
            CallTarget::Space(SPACE),
        )
        .await
        .unwrap_err();
        assert_eq!(repeat.code(), "access.role_not_allowed");
    }
}

async fn assert_repeat_authorization_matrix(h: &Harness, pat: &Caller, shared: &Caller) {
    for (op, caller, expected) in [
        (
            WriteOperation::SetPersonalContext,
            pat,
            "token.personal_context_not_allowed",
        ),
        (
            WriteOperation::SetPersonalContext,
            shared,
            "agent_sign_in.audience_not_allowed",
        ),
        (
            WriteOperation::DeletePersonalContext,
            &h.agent,
            "caller.person_only",
        ),
        (
            WriteOperation::ApprovePersonalContextProposal,
            &h.agent,
            "caller.person_only",
        ),
        (
            WriteOperation::DeclinePersonalContextProposal,
            &h.agent,
            "caller.person_only",
        ),
        (
            WriteOperation::ProposePersonalContext,
            &h.person,
            "knowledge.agent_only",
        ),
    ] {
        let err = authorize_repeat(&h.state, caller, op, CallTarget::Space(SPACE))
            .await
            .unwrap_err();
        assert_eq!(err.code(), expected);
    }
    for (op, caller) in [
        (WriteOperation::SetPersonalContext, &h.person),
        (WriteOperation::SetPersonalContext, &h.agent),
        (WriteOperation::DeletePersonalContext, &h.person),
        (WriteOperation::ApprovePersonalContextProposal, &h.person),
        (WriteOperation::DeclinePersonalContextProposal, &h.person),
        (WriteOperation::ProposePersonalContext, &h.agent),
    ] {
        authorize_repeat(&h.state, caller, op, CallTarget::Space(SPACE))
            .await
            .unwrap();
    }
}
