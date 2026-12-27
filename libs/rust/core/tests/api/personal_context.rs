mod backup_restore;
mod propose_knowledge;

use std::env;
use std::error::Error;
use std::sync::Arc;
use std::time::SystemTime;

use lorebay_core::{
    AgentDepartureInput, AgentMembershipEffect, CallTarget, Caller, DeletePersonalContextInput,
    FORBIDDEN_PERSONAL_CONTEXT_SELECTORS, IneligibleReason, KnowledgeFilters, LibraryState,
    NewTenant, PERSONAL_CONTEXT_DISCLOSURE, PERSONAL_CONTEXT_MAX_CHARACTERS, PersonDetails,
    PersonalContextAccess, PersonalContextAgentWriter, PersonalContextError,
    PersonalContextTextError, PersonalContextVendor, PersonalContextWriter, Position,
    RemovalConfirmation, RemovedTextItem, RemovedTextKind, SetPersonalContextInput,
    SpaceMemberError, SpaceRole, StoredReason, TenantDetails, TenantKind, WriteCall,
    WriteOperation, Written, add_person, add_space_member, authorize_repeat, create_tenant,
    delete_personal_context, delete_personal_namespace, get_personal_context,
    get_personal_context_with_selectors, list_knowledge, list_spaces, preview_agent_departure,
    read_events, read_space_knowledge_part5, remove_agent, set_personal_context,
    validate_personal_context_selectors, write_once,
};
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, DatabaseRateLimitStore, IdempotencyCaller, IdempotencyKey, KeyedWrite,
    RecordedOutcome, RequestDigest, RouteCall,
};
use lorebay_messages::Message;
use lorebay_problem::ExitCodes;
use lorebay_storage::BlobStore;
use lorebay_types::SystemClock;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, TransactionTrait};
use serde_json::{Value, to_value};
use uuid::Uuid;

use crate::space_hold::hold_for_review;

use super::helpers::{
    Fixture, Gates, JournalingBlobStore, Pc, Records, SPACE, TestCallerResolver, admit,
    admit_agent, mk_space, org_member, page, pc_err, rm_person, uid, with_postgres, with_sqlite,
};

pub(super) struct Harness {
    pub(super) agent: Caller,
    agent_id: Uuid,
    pub(super) person: Caller,
    records: Records,
    pub(super) resolver: Arc<TestCallerResolver>,
    pub(super) state: LibraryState,
}

impl Harness {
    pub(super) fn from(fixture: &Fixture, use_db_limits: bool) -> Self {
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
            personal_spaces: true,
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

#[expect(
    clippy::disallowed_methods,
    reason = "Test policies supply deliberately verbatim refusal text"
)]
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
        detail: Message::verbatim("Space is held."),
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
    for _ in 0..=agent_write_limit() {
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
    for step in 3..agent_write_limit() {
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
    for _ in 0..=agent_write_limit() {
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
    for step in 0..agent_write_limit() {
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
    let preview = to_value(problem.document(ExitCodes::Omit).preview.unwrap()).unwrap();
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
    let pc = Pc(&h.state, SPACE);
    let fid = &Uuid::now_v7().to_string();
    let f = pc.prop(viewer_tool, rev, "Blocked");
    pc_err(f, "access.role_not_allowed").await;
    pc_err(pc.ok(viewer, rev, fid), "access.role_not_allowed").await;
    pc_err(pc.no(viewer, rev, fid), "access.role_not_allowed").await;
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

#[tokio::test]
async fn personal_context_proposals_privacy_and_departures() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |f, _| proposals_privacy_and_departures(f).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(proposals_privacy_and_departures).await;
    }
}

pub(super) async fn admit_bot(fix: &Fixture, h: &Harness, sp: &Caller, name: &str) -> Caller {
    let mut bot = fix.agent_named(sp, name).await;
    bot.agent_sign_in_id = Some("tool-sign-in".into());
    admit(&h.state, &bot, SPACE).await;
    bot
}

async fn proposals_privacy_and_departures(fix: &Fixture) {
    let h = Harness::from(fix, false);
    fix.space().await;
    admit(&h.state, &h.agent, SPACE).await;
    assert_proposal_workflow_and_chat_agreement(fix, &h).await;
    assert_decline_and_approve_edges(fix, &h).await;
    assert_viewer_agent_and_privacy(fix, &h).await;
    assert_space_and_org_departure_erasures(fix, &h).await;
    assert_personal_namespace_erasure(fix, &h).await;
}

async fn assert_proposal_workflow_and_chat_agreement(fix: &Fixture, h: &Harness) {
    let (pc, p, a) = (Pc(&h.state, SPACE), &h.person, &h.agent);
    let body = "Prefer concise bullets";
    let rev = &pc.get(p).await.revision;
    let p_in = "Prefer concise bullets<!-- strip -->";
    let p1 = pc.prop(a, rev, p_in).await.unwrap();
    assert!(p1.current_text.is_none() && p1.revision == *rev);
    assert_eq!(p1.proposal.text, body);
    assert_eq!(p1.removed.len(), 1);
    assert_eq!(pc.get(p).await.proposals.unwrap().len(), 1);
    let ap = to_value(pc.get(a).await).unwrap();
    assert!(ap.get("proposals").is_none());

    let o = &admit_bot(fix, h, p, "other").await;
    pc_err(pc.prop(o, rev, "X"), "knowledge.context_proposal_pending").await;
    let pid = &p1.proposal.id;
    let bad_rev = &Uuid::now_v7().to_string();
    pc_err(pc.agree(a, bad_rev, pid, body), "knowledge.context_changed").await;
    pc_err(pc.agree(o, rev, pid, body), "not_found.generic").await;
    for (bad, expect_removed) in [
        ("Changed text", false),
        ("Prefer concise bullets<!-- x -->", true),
    ] {
        let err = pc.agree(a, rev, pid, bad).await.unwrap_err();
        assert_eq!(err.code(), "validation.failed");
        let msg = err.to_string();
        assert!(msg.starts_with("Save the exact suggestion you showed "));
        assert!(matches!(
            err,
            PersonalContextError::Validation { ref removed, .. }
                if !removed.is_empty() == expect_removed
        ));
        assert_eq!(msg.contains("hidden character removed"), expect_removed);
    }
    let agreed = pc.agree(a, rev, pid, body).await.unwrap();
    assert!(agreed.changed && agreed.approved_by.is_none() && agreed.revision != *rev);
    assert_eq!(pc.get(p).await.proposals, Some(vec![]));
}

async fn assert_decline_and_approve_edges(fix: &Fixture, h: &Harness) {
    let (pc, p, a) = (Pc(&h.state, SPACE), &h.person, &h.agent);
    let read = pc.get(p).await;
    let r = &read.revision;
    let cur = read.text.as_deref().unwrap();
    let noop_prop = pc
        .prop(a, r, &format!("{cur}<!-- h -->"))
        .await
        .unwrap_err();
    assert_eq!(noop_prop.code(), "validation.failed");
    assert!(noop_prop.to_string().contains("hidden character removed"));
    assert!(matches!(
        noop_prop,
        PersonalContextError::Validation { ref removed, .. } if removed.len() == 1
    ));
    pc_err(pc.prop(p, r, "Note"), "knowledge.agent_only").await;

    let id2 = &pc.prop(a, r, "Draft v2").await.unwrap().proposal.id;
    pc_err(pc.ok(a, r, id2), "caller.person_only").await;
    pc_err(pc.no(a, r, id2), "caller.person_only").await;
    let (stale_r, bad_id) = (&Uuid::now_v7().to_string(), &Uuid::now_v7().to_string());
    pc_err(pc.ok(p, stale_r, bad_id), "knowledge.context_changed").await;
    pc_err(pc.no(p, stale_r, bad_id), "knowledge.context_changed").await;
    pc_err(pc.ok(p, r, bad_id), "not_found.generic").await;
    pc_err(pc.no(p, r, bad_id), "not_found.generic").await;

    let g = Gates {
        caller: Some(h.resolver.clone()),
        ..Gates::default()
    };
    let nj = fix.state_with(g);
    assert!(Pc(&nj, SPACE).no(p, r, id2).await.is_err());
    assert!(Pc(&nj, SPACE).ok(p, r, id2).await.is_err());

    use lorebay_core::{SpaceHoldScope::Tenant, change_space_hold};
    hold_for_review(&h.state, &p.tenant_id, Tenant)
        .await
        .unwrap();
    pc_err(pc.ok(p, r, id2), "space.held").await;
    let dec = pc.no(p, r, id2).await.unwrap();
    assert_eq!(&dec.revision, r);
    assert_eq!(pc.get(p).await.proposals, Some(vec![]));
    change_space_hold(&h.state, &p.tenant_id, Tenant, None)
        .await
        .unwrap();
    pc_err(pc.ok(p, r, id2), "not_found.generic").await;
    pc_err(pc.no(p, r, id2), "not_found.generic").await;

    let p3 = pc.prop(a, r, "Approved v3").await.unwrap();
    let ok = pc.ok(p, r, &p3.proposal.id).await.unwrap();
    assert!(to_value(&ok).unwrap().get("text").is_none());
    assert_eq!(ok.approved_by.id, p.person_id);
    assert_ne!(ok.revision, *r);
    pc_err(pc.ok(p, r, &p3.proposal.id), "knowledge.context_changed").await;
    pc_err(pc.ok(p, &ok.revision, &p3.proposal.id), "not_found.generic").await;
    let after = pc.get(p).await;
    assert_eq!(after.text.as_deref(), Some("Approved v3"));
    assert_eq!(after.proposals, Some(vec![]));
}

async fn assert_viewer_agent_and_privacy(fix: &Fixture, h: &Harness) {
    let (s, p, pc) = (&h.state, &h.person, Pc(&h.state, SPACE));
    let rev = &pc.get(p).await.revision;
    let keep_txt = "Survives agent removal";
    let keep = pc.prop(&h.agent, rev, keep_txt).await.unwrap();
    let aid = h.agent_id.to_string();
    remove_agent(s, p, SPACE, &aid, true).await.unwrap();
    assert_eq!(pc.get(p).await.proposals.unwrap().len(), 1);
    let sp = list_spaces(s, p, page(), None).await.unwrap();
    let f = KnowledgeFilters::new(None, None).unwrap();
    assert!(
        matches!(&sp.items[0], lorebay_core::ListedSpace::Member(space) if space.counts.knowledge == 0)
    );
    let kn = list_knowledge(s, p, SPACE, page(), f).await.unwrap();
    assert!(kn.items.is_empty());
    let p5 = read_space_knowledge_part5(s, p, SPACE).await.unwrap();
    let j5 = to_value(&p5).unwrap().to_string();
    assert!(!j5.contains(keep_txt) && !j5.contains("Approved v3"));

    let ok = pc.ok(p, rev, &keep.proposal.id).await.unwrap();
    assert!(
        matches!(ok.writer, PersonalContextWriter::Agent { ref name, .. } if name == "research")
    );
    assert_departure_previews(fix, h, &ok.revision).await;
}

async fn assert_departure_previews(fix: &Fixture, h: &Harness, rev: &str) {
    let (s, p, pc) = (&h.state, &h.person, Pc(&h.state, SPACE));
    let bot = admit_bot(fix, h, p, "preview-bot").await;
    pc.prop(&bot, rev, "Bot private draft").await.unwrap();
    let tx = fix.database.begin().await.unwrap();
    let bid = bot.agent.unwrap().id;
    let b = AgentDepartureInput::builder().agent_id(bid).space_id(None);
    let reason = StoredReason::Words("check".into());
    let b = b.cause("agent_removed").reason(reason).actor_id(None);
    let inp = b.now(0).membership(AgentMembershipEffect::Remove).build();
    let prev = preview_agent_departure(&tx, &p.tenant_id, &inp)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (
            prev.spaces,
            prev.working_tasks,
            prev.planned_assignments,
            prev.requests
        ),
        (1, 0, 0, 0)
    );
    assert!(
        !to_value(&prev)
            .unwrap()
            .to_string()
            .contains("Bot private draft")
    );

    let (pu, _) = org_member(s, &h.resolver, p, "prev-u", &[SPACE]).await;
    let pur = pc
        .set(&pu, &pc.get(&pu).await.revision, "Pu saved")
        .await
        .unwrap()
        .revision;
    let pu_bot = admit_bot(fix, h, &pu, "pu-bot").await;
    pc.prop(&pu_bot, &pur, "Pu pending").await.unwrap();
    let rm_res = pc
        .rm(p, ("prev-u", None), RemovalConfirmation::Preview)
        .await;
    assert!(matches!(
        rm_res,
        Err(SpaceMemberError::ConfirmPreview(ref pv))
            if pv.requests.is_empty()
                && pv.agents.len() == 1
                && (
                    pv.agents[0].tasks_canceled,
                    pv.agents[0].planned_tasks_returned,
                    pv.agents[0].requests_withdrawn
                ) == (0, 0, 0)
    ));

    let pc_rec = |r: &lorebay_core::OperationWriteRecord| {
        format!("{:?}", r.operation).contains("PersonalContext")
    };
    assert!(!h.records.lock().unwrap().iter().flatten().any(pc_rec));
    let evs = read_events(&fix.database, Position::START, 1_000)
        .await
        .unwrap();
    assert!(!evs.iter().any(|e| e.operation.contains("PersonalContext")));
}

async fn assert_space_and_org_departure_erasures(fix: &Fixture, h: &Harness) {
    let (s, p, pc) = (&h.state, &h.person, Pc(&h.state, SPACE));
    let keep = mk_space(s, p, "keep-space").await;
    let (ben, ben_id) = org_member(s, &h.resolver, p, "ben", &[SPACE, &keep]).await;
    let r1 = pc.get(&ben).await.revision;
    let s1 = pc.set(&ben, &r1, "Ben space 1").await.unwrap();
    let pc_k = Pc(s, &keep);
    let r2 = pc_k.get(&ben).await.revision;
    pc_k.set(&ben, &r2, "Ben space 2").await.unwrap();

    let nj = fix.state_with(Gates::default());
    let cf = RemovalConfirmation::Confirmed;
    assert!(Pc(&nj, SPACE).rm(p, ("ben", None), cf).await.is_err());
    let before = fix.personal_context_erasure.entries().len();
    pc.rm(p, ("ben", None), cf).await.unwrap();
    assert_eq!(fix.personal_context_erasure.entries().len(), before + 1);
    let add1 = add_space_member(s, p, SPACE, "ben", SpaceRole::Contributor);
    add1.await.unwrap();
    let rejoined = pc.get(&ben).await;
    assert!(rejoined.text.is_none() && rejoined.revision != s1.revision);
    assert_eq!(pc_k.get(&ben).await.text.as_deref(), Some("Ben space 2"));

    assert!(rm_person(&nj, &p.tenant_id, &ben_id).await.is_err());
    rm_person(s, &p.tenant_id, &ben_id).await.unwrap();
    assert_eq!(fix.personal_context_erasure.entries().len(), before + 2);
    let d = PersonDetails::new("ben".into(), "ben".into()).unwrap();
    let tid = &p.tenant_id;
    let ap = s.run_write(async |w| add_person(w, tid, TenantKind::Org, &ben_id, d).await);
    ap.await.unwrap();
    let add2 = add_space_member(s, p, &keep, "ben", SpaceRole::Contributor);
    add2.await.unwrap();
    assert_eq!(pc_k.get(&ben).await.text, None);
}

async fn assert_personal_namespace_erasure(fix: &Fixture, h: &Harness) {
    let pt = Uuid::now_v7().to_string();
    let pp = Uuid::now_v7().to_string();
    let (s, mut pc) = (&h.state, h.person.clone());
    (pc.tenant_id, pc.tenant_kind, pc.person_id) = (pt.clone(), TenantKind::Personal, pp.clone());
    pc.person_sign_in_id = Some("person-sign-in".into());
    let slug = "personal-ns".to_owned().try_into().unwrap();
    let td = TenantDetails::new("Personal".to_owned(), slug).unwrap();
    let b = NewTenant::builder()
        .kind(TenantKind::Personal)
        .creator_account_id(None);
    let nt = b.id(pt.clone()).creator_person_id(None).details(td).build();
    let ct = s.run_write(async |w| create_tenant(w, None, nt).await);
    ct.await.unwrap();
    let solo = PersonDetails::new("solo".to_owned(), "Solo".to_owned()).unwrap();
    let ap = s.run_write(async |w| add_person(w, &pt, TenantKind::Personal, &pp, solo).await);
    ap.await.unwrap();
    let sp = mk_space(s, &pc, "personal-space").await;
    let rev = Pc(s, &sp).get(&pc).await.revision;
    Pc(s, &sp).set(&pc, &rev, "Personal secret").await.unwrap();
    let dn = s.run_write(async |w| delete_personal_namespace(w, &pt, &fix.registry).await);
    dn.await.unwrap();
    let tbl = Alias::new("space_personal_context");
    let mut q = Query::select()
        .column(Alias::new("id"))
        .from(tbl)
        .to_owned();
    q.and_where(Expr::col(Alias::new("tenant_id")).eq(uid(&pt)));
    assert!(fix.database.query_one(&q).await.unwrap().is_none());
}

#[tokio::test]
async fn write_once_replay_journals_missed_personal_context_erasure() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |f, _| replay_journals_missed_erasure(f).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(replay_journals_missed_erasure).await;
    }
}

async fn replay_journals_missed_erasure(fixture: &Fixture) {
    fixture.space().await;
    let h = Harness::from(fixture, false);
    let space_id = lorebay_core::read_space(&h.state, &h.agent, SPACE)
        .await
        .unwrap()
        .id;
    let blobs = Arc::new(JournalingBlobStore::default());
    let sink = fixture.personal_context_erasure.clone();
    sink.attach_journal(fixture.runtime.clone(), blobs.clone());
    let r0 = h.read(&h.agent).await.unwrap().revision;
    let r1 = Pc(&h.state, SPACE)
        .set(&h.agent, &r0, "v1")
        .await
        .unwrap()
        .revision;
    let route = RouteCall::builder()
        .method("tools/call")
        .route("set_personal_context")
        .tenant_id(uid(&fixture.person.tenant_id))
        .object_ids(vec![uid(&space_id)])
        .build();
    let keyed = KeyedWrite::builder()
        .caller(IdempotencyCaller::Agent(h.agent_id))
        .key(IdempotencyKey::parse_any(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY).unwrap())
        .call(route.clone())
        .digest(RequestDigest::route_only(&route).unwrap())
        .received_at(SystemTime::now())
        .build();
    blobs.set_fail_append(true);
    let input = SetPersonalContextInput::builder()
        .revision(r1)
        .text("v2")
        .build();
    let call = WriteCall::builder()
        .caller(&h.agent)
        .keyed(Some(&keyed))
        .operation(WriteOperation::SetPersonalContext)
        .target(CallTarget::Space(SPACE))
        .build();
    assert!(keyed_set(&h, call.clone(), input.clone()).await.is_err());
    assert!(
        blobs
            .list_journal("", None)
            .await
            .unwrap()
            .entries
            .is_empty()
    );
    blobs.set_fail_append(false);
    assert!(matches!(
        keyed_set(&h, call, input).await.unwrap(),
        Written::Repeated(outcome) if outcome.erasure_entry_id.is_some()
    ));
    assert_eq!(blobs.list_journal("", None).await.unwrap().entries.len(), 1);
}

async fn keyed_set(
    h: &Harness,
    call: WriteCall<'_>,
    input: SetPersonalContextInput,
) -> anyhow::Result<Written<lorebay_core::SetPersonalContextResult>> {
    write_once(&h.state, call, async |write| {
        let res = set_personal_context(write, &h.agent, SPACE, input).await?;
        let out = RecordedOutcome {
            status: 200,
            result_ids: Vec::new(),
            erasure_entry_id: res.erasure_entry_id,
        };
        Ok::<_, anyhow::Error>((res, out))
    })
    .await
}

#[tokio::test]
async fn archived_space_keeps_personal_context_private_controls_available() {
    with_postgres(async |fixture| archived_context(fixture).await).await;
    with_sqlite(async |fixture, _| archived_context(fixture).await).await;
}

async fn archived_context(fixture: &Fixture) {
    use super::helpers::change_space_member_role;
    use lorebay_core::{NewSpace, archive_space, create_space_as_owner};
    let h = Harness::from(fixture, false);
    fixture.space().await;

    let (viewer, _) = org_member(&h.state, &h.resolver, &h.person, "observer", &[SPACE]).await;
    change_space_member_role(&h.state, &h.person, SPACE, "observer", SpaceRole::Viewer)
        .await
        .unwrap();
    let empty_space = create_space_as_owner(
        &h.state,
        &h.person,
        NewSpace::new("Other".into(), None).unwrap(),
    )
    .await
    .unwrap();
    fixture.join_agent(&fixture.agent, &empty_space.id).await;
    let empty = Pc(&h.state, &empty_space.id);
    let draft = empty
        .prop(
            &h.agent,
            &empty.get(&h.person).await.revision,
            "Add context",
        )
        .await
        .unwrap();
    archive_space(&h.state, &fixture.person, &empty_space.id, true)
        .await
        .unwrap();
    empty
        .no(&h.person, &draft.revision, &draft.proposal.id)
        .await
        .unwrap();
    let cleared = empty.get(&h.person).await;
    assert!(cleared.text.is_none() && cleared.proposals == Some(vec![]));
    check_archived_context(&h, &fixture.person, &viewer).await;
}

async fn check_archived_context(h: &Harness, owner: &Caller, viewer: &Caller) {
    use lorebay_core::archive_space;
    let context = Pc(&h.state, SPACE);
    let revision = context.get(&h.person).await.revision;
    let saved = context
        .set(&h.person, &revision, "Keep private")
        .await
        .unwrap();
    let draft = context
        .prop(&h.agent, &saved.revision, "Keep comments private")
        .await
        .unwrap();
    archive_space(&h.state, owner, SPACE, true).await.unwrap();
    pc_err(
        context.set(&h.person, &saved.revision, "Changed"),
        "space.archived",
    )
    .await;
    pc_err(
        context.ok(&h.person, &draft.revision, &draft.proposal.id),
        "space.archived",
    )
    .await;
    pc_err(
        context.prop(&h.agent, &saved.revision, "Changed"),
        "space.archived",
    )
    .await;
    let share = lorebay_core::ProposeKnowledgeFromPersonalContextInput::builder()
        .first_line(Some(1))
        .last_line(Some(1))
        .path(Some("guide.md".to_owned()))
        .summary(Some("A guide".to_owned()))
        .revision(Some(saved.revision.clone()))
        .confirm(true)
        .build();
    pc_err(
        h.state.run_write(async |write| {
            lorebay_core::propose_knowledge_from_personal_context(write, &h.person, SPACE, share)
                .await
        }),
        "space.archived",
    )
    .await;
    let viewer_revision = context.get(viewer).await.revision;
    pc_err(
        context.set(viewer, &viewer_revision, "Viewer text"),
        "access.role_not_allowed",
    )
    .await;
    delete_archived_context(h, &saved.revision).await;
}

async fn delete_archived_context(h: &Harness, revision: &str) {
    let context = Pc(&h.state, SPACE);
    let preview = h
        .state
        .run_write(async |write| {
            delete_personal_context(
                write,
                &h.person,
                SPACE,
                DeletePersonalContextInput::builder()
                    .confirm(false)
                    .revision(revision.to_owned())
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(preview.code(), "validation.failed");
    assert_eq!(
        context.get(&h.person).await.text.as_deref(),
        Some("Keep private")
    );
    hold_for_review(
        &h.state,
        &h.person.tenant_id,
        lorebay_core::SpaceHoldScope::Tenant,
    )
    .await
    .unwrap();
    context.del(&h.person, revision).await.unwrap();
    let deleted = context.get(&h.person).await;
    assert!(deleted.text.is_none() && deleted.proposals == Some(vec![]));
}

fn agent_write_limit() -> u32 {
    lorebay_core::AgentSettings::default()
        .writes_per_minute
        .get()
}
