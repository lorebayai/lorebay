use std::sync::Arc;
use std::time::SystemTime;

use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_core::{
    AgentFileStore, AllowAll, Allowance, CallContext, CallOperation, CallTarget, Caller,
    CallerPolicy, CreatedTask, KnowledgeEntry, KnowledgeTarget, KnowledgeWriteOutcome,
    LibraryState, LinkAddress, NewAgentFileLink, NewKnowledgeEntry, PageOptions, Pin, PinCallIds,
    PinError, PinPage, PinTargetKind, Refusal, RefusalKind, RemovalConfirmation, SpaceHoldScope,
    SpaceRole, VersionedKnowledgeTarget, WriteCall, WriteOperation, Written, add_pin,
    add_space_member, archive_space, change_space_hold, create_knowledge_entry, delete_agent_file,
    delete_knowledge_entry, delete_task, file_purge_functions, link_agent_file, list_pins,
    move_pin, pin_purge_functions, prepare_pin_add, prepare_pin_record, read_space, remove_pin,
    remove_space_member, replay_pin, replay_pin_remove, resolve_space, write_once,
};
use lorebay_http::PageSizes;
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite,
    RecordedOutcome, RequestDigest, RouteCall,
};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, PurgeClass, PurgeRequest, PurgeStep, Scope, ScopeKind,
    erase,
};
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Func, Order, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, TestCallerResolver, change_space_member_role,
    finish_registration, new_space, next_pid, org_member, page, register, target, uid,
    wait_for_events, with_postgres, with_sqlite,
};
use super::space_hold::{hold_for_review, review_hold};

#[tokio::test]
async fn pins_list_checks_space_membership_and_person_caller() {
    with_postgres(assert_list_access).await;
    with_sqlite(async |fixture, _| assert_list_access(fixture).await).await;
}

async fn assert_list_access(fixture: &Fixture) {
    fixture.space().await;
    let (reader, _) = org_member(
        &fixture.state,
        &TestCallerResolver::default(),
        &fixture.person,
        "reader",
        &[],
    )
    .await;
    let error = list_pins(&fixture.state, &reader, SPACE, None, page())
        .await
        .unwrap_err();
    assert_eq!(error.problem().unwrap().code.code, "not_found.generic");
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "reader",
        SpaceRole::Viewer,
    )
    .await
    .unwrap();
    let result = list_pins(&fixture.state, &reader, SPACE, None, page())
        .await
        .unwrap();
    assert_eq!(result.count, 0);
    assert!(result.items.is_empty());
    assert!(result.next_cursor.is_none());
    assert_list_hydrates_entry(fixture, &reader).await;
    let error = list_pins(&fixture.state, &fixture.agent, SPACE, None, page())
        .await
        .unwrap_err();
    assert_eq!(error.problem().unwrap().code.code, "caller.person_only");
}

#[tokio::test]
async fn pins_list_resumes_when_cursor_pin_is_deleted() {
    with_postgres(assert_cursor_continuity).await;
    with_sqlite(async |fixture, _| assert_cursor_continuity(fixture).await).await;
}

async fn assert_cursor_continuity(fixture: &Fixture) {
    fixture.space().await;
    let space = space_id(fixture).await;
    let mut ids = Vec::new();
    for path in ["hidden", "alpha", "bravo", "charlie", "delta"] {
        let entry = create_entry(fixture, path).await;
        ids.push(uid(&entry.id));
        PinOps(&fixture.state, &fixture.person)
            .add(&entry.id, None)
            .await
            .unwrap();
    }
    let hidden = Scope {
        kind: ScopeKind::Record,
        id: ids[0],
    };
    tombstone(fixture, space, hidden).await;

    let first = entry_pin_page(fixture, None).await;
    assert_eq!(first.count, 4);
    assert_eq!(page_targets(&first.items), [(1, ids[1]), (2, ids[2])]);
    assert!(purge(fixture, &hidden, "core.pins", None).await.done);
    assert_eq!(
        entry_pin_page(fixture, None).await.next_cursor,
        first.next_cursor
    );
    let cursor = first.next_cursor.unwrap();
    for id in &ids[1..3] {
        let target = KnowledgeTarget::from_reference(id.to_string()).unwrap();
        let target = VersionedKnowledgeTarget::new(target, 1).unwrap();
        fixture
            .state
            .run_write(async |write| {
                delete_knowledge_entry(write, &fixture.person, SPACE, target).await
            })
            .await
            .unwrap();
    }

    let second = entry_pin_page(fixture, Some(cursor)).await;
    assert_eq!(second.count, 2);
    assert_eq!(page_targets(&second.items), [(1, ids[3]), (2, ids[4])]);
    assert!(second.next_cursor.is_none());
}

async fn entry_pin_page(fixture: &Fixture, cursor: Option<String>) -> PinPage {
    list_pins(
        &fixture.state,
        &fixture.person,
        SPACE,
        Some(PinTargetKind::Entry),
        PageOptions::new(Some(2), cursor, PageSizes::default()).unwrap(),
    )
    .await
    .unwrap()
}

fn page_targets(items: &[Pin]) -> Vec<(i64, Uuid)> {
    items
        .iter()
        .map(|pin| (pin.place, uid(&pin.target.id)))
        .collect()
}

#[tokio::test]
async fn version_purge_removes_pin_and_compacts_survivors() {
    with_postgres(assert_version_purge_removes_pin).await;
    with_sqlite(async |fixture, _| assert_version_purge_removes_pin(fixture).await).await;
}

async fn assert_version_purge_removes_pin(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Pinned file").await;
    let store = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
    let file = finish_registration(fixture, &task, store).await;
    let space = space_id(fixture).await;
    let entry = uid(&create_entry(fixture, "runbooks/restore").await.id);
    let parent = uid(&file.file_id);
    let version = uid(&file.id);
    let outer = file_outer_id(fixture, parent).await;
    seed_locks(fixture, &[space]).await;
    seed_pins(
        fixture,
        space,
        [
            (1, "file", parent, outer, Some(version)),
            (2, "entry", entry, entry, None),
        ],
    )
    .await;
    let list = || list_pins(&fixture.state, &fixture.person, SPACE, None, page());
    let pins = list().await.unwrap();
    assert_eq!(pins.count, 2);
    assert_eq!(page_targets(&pins.items), [(1, parent), (2, entry)]);
    let pinned = pins.items[0].version.as_ref().unwrap();
    assert_eq!((pinned.id, pinned.number), (version, 1));

    let scope = Scope {
        kind: ScopeKind::Version,
        id: version,
    };
    tombstone(fixture, space, scope).await;
    assert_eq!(page_targets(&list().await.unwrap().items), [(1, entry)]);

    let function = file_purge_functions(
        Arc::new(AllowAll),
        fixture.state.events().clone(),
        &lorebay_core::Settings::default(),
    )
    .into_iter()
    .find(|f| f.scope_kind() == scope.kind && f.cause() == ErasureCause::Erasure)
    .unwrap();
    let request = PurgeRequest {
        scope: &scope,
        from: None,
        to: None,
        class: PurgeClass::Hour,
        part: None,
    };
    let tx = fixture.database.begin().await.unwrap();
    assert!(function.purge(&tx, &request).await.unwrap().done);
    tx.rollback().await.unwrap();
    assert_eq!(pin_targets(fixture).await, [(1, parent), (2, entry)]);

    let tx = fixture.database.begin().await.unwrap();
    assert!(function.purge(&tx, &request).await.unwrap().done);
    tx.commit().await.unwrap();
    assert_eq!(pin_targets(fixture).await, [(1, entry)]);
}

async fn file_outer_id(fixture: &Fixture, file: Uuid) -> Uuid {
    fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new("task_id"))
                .from(Alias::new("space_agent_file"))
                .and_where(Expr::col(Alias::new("id")).eq(file)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

#[tokio::test]
async fn pins_purge_bounds_steps_and_compacts_live_spaces() {
    with_postgres(assert_purge_steps).await;
    with_sqlite(async |fixture, _| assert_purge_steps(fixture).await).await;
}

async fn assert_purge_steps(fixture: &Fixture) {
    fixture.space().await;
    let space = space_id(fixture).await;
    let tenant = uid(&fixture.person.tenant_id);
    seed_locks(fixture, &[space]).await;
    let removed = Uuid::now_v7();
    let seeded: Vec<_> = (1..=504)
        .map(|place| {
            let id = Uuid::now_v7();
            let outer = if matches!(place, 2 | 4) { removed } else { id };
            (place, "link", id, outer)
        })
        .collect();
    seed_pins(
        fixture,
        space,
        seeded
            .iter()
            .map(|&(place, kind, id, outer)| (place, kind, id, outer, None)),
    )
    .await;
    let record = Scope {
        kind: ScopeKind::Record,
        id: removed,
    };
    tombstone(fixture, space, record).await;
    let step = purge(fixture, &record, "core.pins", None).await;
    assert!(!step.done);
    assert!(step.last_key.is_none());
    assert_compacted_pins(fixture, &record, &seeded).await;
    assert_tenant_purge(fixture, space, tenant).await;
}

async fn assert_compacted_pins(
    fixture: &Fixture,
    record: &Scope,
    seeded: &[(i64, &str, Uuid, Uuid)],
) {
    let mut after = None;
    let mut done = false;
    for _ in 0..3 {
        let step = purge(fixture, record, "core.pins", after.as_deref()).await;
        after = step.last_key.or(after);
        done = step.done;
        if done {
            break;
        }
    }
    assert!(
        done,
        "two pins should finish purging after four bounded steps"
    );
    let survivors = seeded
        .iter()
        .filter(|row| row.3 != record.id)
        .map(|row| row.2);
    assert_eq!(
        pin_targets(fixture).await,
        (1..).zip(survivors).collect::<Vec<_>>()
    );
}

async fn assert_tenant_purge(fixture: &Fixture, space: Uuid, tenant: Uuid) {
    let mut spaces = vec![space];
    for index in 1..=250 {
        let (_, reference) = fixture
            .state
            .run_write(async |write| {
                new_space(write, &fixture.person, &format!("pins-{index}")).await
            })
            .await
            .unwrap();
        spaces.push(uid(&reference.id));
    }
    seed_locks(fixture, &spaces[1..]).await;
    let scope = Scope {
        kind: ScopeKind::Tenant,
        id: tenant,
    };
    tombstone(fixture, space, scope).await;
    let step = purge(fixture, &scope, "core.pins", None).await;
    assert!(!step.done);
    assert_eq!(pin_targets(fixture).await.len(), 252);
    assert_eq!(count(fixture, "space_pin_lock").await, 251);
    let step = purge(fixture, &scope, "core.pins", step.last_key.as_deref()).await;
    assert!(!step.done);
    assert!(
        purge(fixture, &scope, "core.pins", step.last_key.as_deref())
            .await
            .done
    );
    assert!(pin_targets(fixture).await.is_empty());

    let step = purge(fixture, &scope, "core.pins_lock", None).await;
    assert!(!step.done);
    assert_eq!(count(fixture, "space_pin_lock").await, 1);
    assert!(
        purge(fixture, &scope, "core.pins_lock", step.last_key.as_deref())
            .await
            .done
    );
    assert_eq!(count(fixture, "space_pin_lock").await, 0);
}

#[tokio::test]
async fn pins_lock_refuses_tombstoned_space_without_leaving_row() {
    with_postgres(assert_tombstone_while_waiting).await;
    with_sqlite(async |fixture, _| assert_tombstoned_space(fixture).await).await;
}

async fn assert_tombstoned_space(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Retired space").await;
    let id = space_id(fixture).await;
    tombstone(
        fixture,
        id,
        Scope {
            kind: ScopeKind::Space,
            id,
        },
    )
    .await;
    let error = fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(&task)).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "task.not_found");
    assert_eq!(count(fixture, "space_pin_lock").await, 0);
}

async fn assert_tombstone_while_waiting(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Retired while waiting").await;
    let id = space_id(fixture).await;
    seed_locks(fixture, &[id]).await;
    let holder = fixture.database.begin().await.unwrap();
    holder
        .execute(Query::delete().from_table(Alias::new("space_pin_lock")))
        .await
        .unwrap();

    let (state, mut pid) = fixture.state_reporting_pid();
    let person = fixture.person.clone();
    let deleting = tokio::spawn(async move {
        state
            .run_write(async |write| delete_task(write, &person, target(&task)).await)
            .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    tombstone(
        fixture,
        id,
        Scope {
            kind: ScopeKind::Space,
            id,
        },
    )
    .await;
    holder.commit().await.unwrap();

    let error = deleting.await.unwrap().unwrap_err();
    assert_eq!(error.code(), "space.not_found");
    assert_eq!(count(fixture, "space_pin_lock").await, 0);
}

pub(super) async fn space_id(fixture: &Fixture) -> Uuid {
    fixture
        .state
        .run_server_read::<_, anyhow::Error>(async |handle| {
            let space = resolve_space(handle.transaction(), &fixture.person, SPACE).await?;
            Ok(uid(&space.id))
        })
        .await
        .unwrap()
}

pub(super) async fn tombstone(fixture: &Fixture, space: Uuid, scope: Scope) {
    mark_content(fixture, space, scope, ErasureCause::Erasure).await;
}

pub(super) async fn mark_content(
    fixture: &Fixture,
    space: Uuid,
    scope: Scope,
    cause: ErasureCause,
) {
    let erasure = Erasure {
        scope,
        tenant_id: Some(uid(&fixture.person.tenant_id)),
        space_id: (scope.kind != ScopeKind::Tenant).then_some(space),
        cause,
        class: PurgeClass::Hour,
    };
    fixture
        .runtime
        .write(async |tx| erase(tx, &fixture.registry, &[erasure], &ErasureParts::new()).await)
        .await
        .unwrap();
}

async fn purge(fixture: &Fixture, scope: &Scope, name: &str, from: Option<&str>) -> PurgeStep {
    let function = pin_purge_functions()
        .into_iter()
        .find(|f| {
            f.name() == name && f.scope_kind() == scope.kind && f.cause() == ErasureCause::Erasure
        })
        .unwrap();
    let request = PurgeRequest {
        scope,
        from,
        to: None,
        class: PurgeClass::Hour,
        part: None,
    };
    fixture
        .runtime
        .write(async |tx| function.purge(tx, &request).await)
        .await
        .unwrap()
}

async fn seed_locks(fixture: &Fixture, spaces: &[Uuid]) {
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new("space_pin_lock"))
        .columns(["space_id", "tenant_id", "created_at"].map(Alias::new));
    let tenant = uid(&fixture.person.tenant_id);
    let at = Utc::now();
    for &space in spaces {
        insert
            .values([space.into(), tenant.into(), at.into()])
            .unwrap();
    }
    fixture.database.execute(&insert).await.unwrap();
}

async fn seed_pins(
    fixture: &Fixture,
    space: Uuid,
    pins: impl IntoIterator<Item = (i64, &'static str, Uuid, Uuid, Option<Uuid>)>,
) {
    let mut insert = Query::insert();
    insert.into_table(Alias::new("space_pin")).columns(
        [
            "id",
            "tenant_id",
            "space_id",
            "target_kind",
            "target_id",
            "outer_id",
            "version_id",
            "place",
            "pinned_by",
            "pinned_at",
            "created_at",
            "updated_at",
        ]
        .map(Alias::new),
    );
    let tenant = uid(&fixture.person.tenant_id);
    let person = uid(&fixture.person.person_id);
    let at = Utc::now();
    for (place, kind, id, outer, version) in pins {
        insert
            .values([
                Uuid::now_v7().into(),
                tenant.into(),
                space.into(),
                kind.into(),
                id.into(),
                outer.into(),
                version.into(),
                place.into(),
                person.into(),
                at.into(),
                at.into(),
                at.into(),
            ])
            .unwrap();
    }
    fixture.database.execute(&insert).await.unwrap();
}

async fn pin_targets(fixture: &Fixture) -> Vec<(i64, Uuid)> {
    let place = Alias::new("place");
    fixture
        .database
        .query_all(
            Query::select()
                .columns([place.clone(), Alias::new("target_id")])
                .from(Alias::new("space_pin"))
                .order_by(place, Order::Asc),
        )
        .await
        .unwrap()
        .into_iter()
        .map(|row| {
            (
                row.try_get_by_index(0).unwrap(),
                row.try_get_by_index(1).unwrap(),
            )
        })
        .collect()
}

async fn count(fixture: &Fixture, table: &str) -> i64 {
    fixture
        .database
        .query_one(
            Query::select()
                .expr(Func::count(Expr::col(Asterisk)))
                .from(Alias::new(table)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

async fn assert_list_hydrates_entry(fixture: &Fixture, reader: &Caller) {
    let entry = create_entry(fixture, "runbooks/restore").await;
    let space = space_id(fixture).await;
    seed_locks(fixture, &[space]).await;
    let id = uid(&entry.id);
    seed_pins(fixture, space, [(1, "entry", id, id, None)]).await;
    let result = list_pins(&fixture.state, reader, SPACE, None, page())
        .await
        .unwrap();
    assert_eq!(result.count, 1);
    let pin = &result.items[0];
    assert_eq!(pin.place, 1);
    assert_eq!(pin.target.id, entry.id);
    assert_eq!(pin.target.path.as_deref(), Some("runbooks/restore"));
    assert_eq!(pin.target.name, "Restore");
}

pub(super) async fn create_entry(fixture: &Fixture, path: &str) -> KnowledgeEntry {
    let outcome = fixture
        .state
        .run_write(async |write| {
            let input = NewKnowledgeEntry::new(
                path.to_owned(),
                Some("Restore".to_owned()),
                "How to restore the workspace.".to_owned(),
                "Restore from the backup.".to_owned(),
            )
            .unwrap();
            create_knowledge_entry(write, &fixture.person, SPACE, input).await
        })
        .await
        .unwrap();
    match outcome {
        KnowledgeWriteOutcome::Direct(entry) => Some(entry.entry),
        KnowledgeWriteOutcome::Proposed(_) => None,
    }
    .unwrap()
}

struct PinOps<'a>(&'a LibraryState, &'a Caller);

impl PinOps<'_> {
    async fn add(&self, reference: &str, version: Option<i64>) -> Result<Pin, PinError> {
        self.0
            .run_write(async |w| add_pin(w, self.1, SPACE, (reference, version), None).await)
            .await
    }

    async fn move_to(&self, reference: &str, place: i64) -> Result<Pin, PinError> {
        self.0
            .run_write(async |w| move_pin(w, self.1, SPACE, (reference, place), None).await)
            .await
    }

    async fn remove(&self, reference: &str) -> Result<(), PinError> {
        self.0
            .run_write(async |w| remove_pin(w, self.1, SPACE, reference, None).await)
            .await
    }

    async fn list(&self) -> Vec<Pin> {
        list_pins(self.0, self.1, SPACE, None, page())
            .await
            .unwrap()
            .items
    }
}

async fn both(run: impl AsyncFn(&Fixture)) {
    with_postgres(async |fixture| run(fixture).await).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

fn code(error: PinError) -> &'static str {
    let problem = error.problem();
    assert!(problem.is_some(), "{error:?}");
    problem.unwrap().code.code
}

async fn create_file(fixture: &Fixture, task: &CreatedTask) -> AgentFileStore {
    let store = register(&fixture.state, &fixture.streams, &fixture.agent, task).await;
    finish_registration(fixture, task, store).await
}

#[tokio::test]
async fn pins_resolve_addresses_by_kind_and_reject_ambiguous_paths() {
    both(assert_address_grammar).await;
}

async fn assert_address_grammar(fixture: &Fixture) {
    fixture.space().await;
    let pins = PinOps(&fixture.state, &fixture.person);
    let task = fixture.task("Pinned report").await;
    let file = create_file(fixture, &task).await;
    let path = format!("{}/report.bin", task.key);
    let entry = create_entry(fixture, &path).await;
    assert_eq!(
        code(pins.add(&path, None).await.unwrap_err()),
        "validation.failed"
    );
    assert_eq!(
        code(pins.add(task.task_id.expose(), None).await.unwrap_err()),
        "pin.not_offered"
    );

    let address = format!("http://localhost/team/team/files/{path}");
    let pinned = pins.add(&format!("{address}?v=1"), None).await.unwrap();
    assert_eq!(
        (pinned.target.kind, pinned.target.id),
        (PinTargetKind::File, file.file_id.clone())
    );
    let version = pinned.version.unwrap();
    assert_eq!((version.id, version.number), (uid(&file.id), 1));
    assert_version_errors(&pins, &address).await;
    let knowledge = pins
        .add(&format!("/team/team/knowledge/{path}"), None)
        .await
        .unwrap();
    assert_eq!(
        (knowledge.place, knowledge.target.kind, knowledge.target.id),
        (2, PinTargetKind::Entry, entry.id)
    );
    assert_eq!(
        code(pins.add(&entry.key, Some(1)).await.unwrap_err()),
        "not_found.generic"
    );
    assert_eq!(
        code(
            pins.add(&format!("/team/team/files/{}", entry.key), None)
                .await
                .unwrap_err()
        ),
        "not_found.generic"
    );
    assert_eq!(
        code(pins.add("/foreign/team/files/F-1", None).await.unwrap_err()),
        "not_found.generic"
    );
    assert_short_link_policy(fixture, &pins).await;
    assert_address_values(fixture, &pins, &task.key).await;
}

async fn assert_address_values(fixture: &Fixture, pins: &PinOps<'_>, task_key: &str) {
    let path = "guide";
    let entry = create_entry(fixture, path).await;
    let chapter = create_entry(fixture, &format!("{path}#setup")).await;
    let address = format!("/team/team/knowledge/{path}");
    for (reference, expected) in [
        (format!("{address}#setup"), &entry.id),
        (format!("{address}%23setup"), &chapter.id),
        (format!("{path}#setup"), &chapter.id),
    ] {
        assert_eq!(
            &pins.add(&reference, None).await.unwrap().target.id,
            expected
        );
    }
    for reference in [
        format!("/team/team/files/{task_key}/a%00b"),
        format!("/team/team/files/{task_key}/a%+1b"),
        format!("{task_key}/a\0b"),
    ] {
        assert_eq!(
            code(pins.add(&reference, None).await.unwrap_err()),
            "validation.failed"
        );
    }
}

async fn assert_version_errors(pins: &PinOps<'_>, address: &str) {
    assert_eq!(
        code(pins.add(&format!("{address}?v=0"), None).await.unwrap_err()),
        "validation.failed"
    );
    assert_eq!(
        code(
            pins.add(&format!("{address}?v=1"), Some(2))
                .await
                .unwrap_err()
        ),
        "validation.failed"
    );
    assert_eq!(
        code(pins.add(&format!("{address}?v=2"), None).await.unwrap_err()),
        "not_found.generic"
    );
}

async fn assert_short_link_policy(fixture: &Fixture, pins: &PinOps<'_>) {
    let space = read_space(pins.0, pins.1, SPACE).await.unwrap();
    let link = space.short_link.unwrap();
    assert_eq!(
        code(pins.add(&link, None).await.unwrap_err()),
        "pin.not_offered"
    );
    let denied = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_link",
            space_id: Some(space.id),
        })),
        ..Gates::default()
    });
    let denied = PinOps(&denied, pins.1);
    assert_eq!(
        code(denied.add(&link, None).await.unwrap_err()),
        "not_found.generic"
    );
}

#[tokio::test]
async fn pins_skip_erased_versions_and_keep_removed_content() {
    both(assert_file_version_visibility).await;
}

async fn assert_file_version_visibility(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Repeated report").await;
    let erased = create_file(fixture, &task).await;
    let pins = PinOps(&fixture.state, &fixture.person);
    let path = format!("{}/report.bin", task.key);
    let first = pins.add(&path, Some(1)).await.unwrap();
    let live = create_file(fixture, &task).await;
    assert_eq!(live.file_id, erased.file_id);
    assert_eq!(pins.list().await[0].newer, Some(2));
    let pinned = pins.add(&path, None).await.unwrap();
    assert_eq!(pinned.place, first.place);
    assert_eq!(pinned.newer, None);
    let space = space_id(fixture).await;
    tombstone(
        fixture,
        space,
        Scope {
            kind: ScopeKind::Version,
            id: uid(&erased.id),
        },
    )
    .await;
    assert_eq!(
        code(pins.add(&path, Some(1)).await.unwrap_err()),
        "not_found.generic"
    );
    assert_eq!(pinned.target.id, live.file_id);
    let version = pinned.version.as_ref().unwrap();
    assert_eq!((version.id, version.number), (uid(&live.id), 2));
    let scope = Scope {
        kind: ScopeKind::Version,
        id: uid(&live.id),
    };
    mark_content(fixture, space, scope, ErasureCause::Removal).await;
    let again = pins.add(&live.key, None).await.unwrap();
    assert_eq!(again.pinned_at, pinned.pinned_at);
    assert_pin_events(
        fixture,
        &[
            ("pin.added", &live.file_id, "file"),
            ("pin.added", &live.file_id, "file"),
        ],
    )
    .await;
    assert_eq!(page_targets(&pins.list().await), [(1, uid(&live.file_id))]);

    tombstone(fixture, space, scope).await;
    assert!(pins.list().await.is_empty());
    assert_eq!(
        code(pins.add(&live.key, None).await.unwrap_err()),
        "not_found.generic"
    );
    assert!(purge(fixture, &scope, "core.pins", None).await.done);
}

#[tokio::test]
async fn pins_move_and_remove_live_version_after_latest_erasure() {
    both(assert_older_pin_writes).await;
}

async fn assert_older_pin_writes(fixture: &Fixture) {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let pins = PinOps(state, owner);
    let task = fixture.task("Repeated report").await;
    let first = create_file(fixture, &task).await;
    let ids = prepare_pin_add(state, owner, SPACE, &first.key, Some(1))
        .await
        .unwrap();
    pins.add(&first.key, Some(1)).await.unwrap();
    let entry = create_entry(fixture, "runbooks/restore").await;
    pins.add(&entry.key, None).await.unwrap();
    let second = create_file(fixture, &task).await;
    let latest = create_file(fixture, &task).await;
    assert_eq!(pins.list().await[0].newer, Some(3));
    let space = space_id(fixture).await;
    let scope = Scope {
        kind: ScopeKind::Version,
        id: uid(&latest.id),
    };
    tombstone(fixture, space, scope).await;
    assert_eq!(pins.list().await[0].newer, Some(2));
    let other = Scope {
        kind: ScopeKind::Version,
        id: uid(&second.id),
    };
    tombstone(fixture, space, other).await;
    assert_eq!(pins.list().await[0].newer, None);
    let moved_ids = prepare_pin_record(state, owner, SPACE, &first.key, WriteOperation::MovePin)
        .await
        .unwrap();
    assert_eq!(moved_ids, ids);
    let moved = pins.move_to(&first.key, 2).await.unwrap();
    assert_eq!(moved.place, 2);
    assert_eq!(moved.version.unwrap().id, uid(&first.id));
    assert_eq!(replay_pin(state, owner, SPACE, ids).await.unwrap().place, 2);
    pins.remove(&first.key).await.unwrap();
    replay_pin_remove(state, owner, SPACE, ids).await.unwrap();
    assert_eq!(page_targets(&pins.list().await), [(1, uid(&entry.id))]);
}

#[tokio::test]
async fn pins_move_visible_places_and_emit_one_event_per_change() {
    both(assert_visible_moves).await;
}

async fn assert_visible_moves(fixture: &Fixture) {
    fixture.space().await;
    let pins = PinOps(&fixture.state, &fixture.person);
    let entry = create_entry(fixture, "private").await;
    pins.add(&entry.key, None).await.unwrap();
    let task = fixture.task("Links and files").await;
    let file = create_file(fixture, &task).await;
    let link = fixture
        .state
        .run_write(async |w| {
            let input = NewAgentFileLink::builder()
                .address(LinkAddress::try_from("https://example.com/report".to_owned()).unwrap())
                .build();
            link_agent_file(w, &fixture.agent, target(&task), input).await
        })
        .await
        .unwrap()
        .file;
    assert_eq!(pins.add(&file.key, None).await.unwrap().place, 2);
    let linked = pins.add(&link.key, None).await.unwrap();
    assert_eq!(
        (linked.place, linked.target.kind, linked.version.is_none()),
        (3, PinTargetKind::Link, true)
    );
    assert_eq!(
        code(pins.add(&link.key, Some(1)).await.unwrap_err()),
        "not_found.generic"
    );

    assert_invalid_selectors(&pins, &file).await;
    assert_filtered_move(fixture, &pins, [&entry.id, &file.file_id, &link.id]).await;
    pins.remove(&link.key).await.unwrap();
    assert_eq!(
        page_targets(&pins.list().await),
        [(1, uid(&entry.id)), (2, uid(&file.file_id))]
    );
    pins.remove(&file.file_id).await.unwrap();
    let refusal = pins
        .remove(&file.file_id)
        .await
        .unwrap_err()
        .problem()
        .unwrap();
    assert_eq!(refusal.code.code, "pin.not_pinned");
    assert_eq!(
        refusal.detail,
        format!("{}/report.bin isn't pinned in Team.", task.key)
    );
    assert_pin_events(
        fixture,
        &[
            ("pin.added", &entry.id, "knowledge"),
            ("pin.added", &file.file_id, "file"),
            ("pin.added", &link.id, "file"),
            ("pin.moved", &link.id, "file"),
            ("pin.removed", &link.id, "file"),
            ("pin.removed", &file.file_id, "file"),
        ],
    )
    .await;
}

async fn assert_invalid_selectors(pins: &PinOps<'_>, file: &AgentFileStore) {
    for record in [
        file.key.to_ascii_lowercase(),
        uid(&file.file_id).simple().to_string(),
    ] {
        assert_eq!(
            code(pins.move_to(&record, 1).await.unwrap_err()),
            "validation.failed"
        );
        assert_eq!(
            code(pins.remove(&record).await.unwrap_err()),
            "validation.failed"
        );
        let error = prepare_pin_record(pins.0, pins.1, SPACE, &record, WriteOperation::RemovePin)
            .await
            .unwrap_err();
        assert_eq!(code(error), "validation.failed");
    }
}

async fn assert_filtered_move(
    fixture: &Fixture,
    pins: &PinOps<'_>,
    [entry, file, link]: [&str; 3],
) {
    let filtered = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_knowledge",
            space_id: None,
        })),
        ..Gates::default()
    });
    let visible = PinOps(&filtered, &fixture.person);
    assert_eq!(
        code(visible.move_to(link, 3).await.unwrap_err()),
        "pin.place_out_of_range"
    );
    assert_eq!(visible.move_to(link, 1).await.unwrap().place, 1);
    assert_eq!(visible.move_to(link, 1).await.unwrap().place, 1);
    assert_eq!(
        page_targets(&visible.list().await),
        [(1, uid(link)), (2, uid(file))]
    );
    assert_eq!(
        page_targets(&pins.list().await),
        [(1, uid(entry)), (2, uid(link)), (3, uid(file))]
    );
}

async fn assert_pin_events(fixture: &Fixture, expected: &[(&str, &String, &str)]) {
    // A later event in the committed prefix guarantees the pin writes are visible.
    let marker = json!(fixture.task("After pin changes").await.task_id.expose());
    let events = wait_for_events(&fixture.database, 1, |event| {
        event.metadata.get("target_public_id") == Some(&marker)
    })
    .await
    .unwrap();
    let task = events
        .iter()
        .find(|event| event.kind == "task.started")
        .unwrap()
        .refs
        .record
        .as_ref()
        .unwrap();
    let observed: Vec<_> = events
        .iter()
        .filter(|event| event.object() == "pin")
        .map(|event| {
            let record = event.refs.record.as_ref().unwrap();
            assert!(event.refs.space_id.is_some());
            assert!(record.key.is_none() && record.token.is_none() && event.metadata.is_empty());
            assert_eq!(
                event.refs.outermost.as_ref(),
                (record.kind == "file").then_some(task)
            );
            (event.kind.as_str(), record.id, record.kind.as_str())
        })
        .collect();
    assert_eq!(
        observed,
        expected
            .iter()
            .map(|(kind, id, record)| (*kind, uid(id), *record))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn pins_serialize_concurrent_moves() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let pins = PinOps(&fixture.state, &fixture.person);
        let mut ids = Vec::new();
        for path in ["first", "second", "third"] {
            let entry = create_entry(fixture, path).await;
            pins.add(&entry.id, None).await.unwrap();
            ids.push(entry.id);
        }
        let (first, last) = tokio::join!(pins.move_to(&ids[0], 3), pins.move_to(&ids[2], 1));
        assert_eq!([first.unwrap().place, last.unwrap().place], [3, 1]);
        assert_eq!(
            page_targets(&pins.list().await),
            [(1, uid(&ids[2])), (2, uid(&ids[1])), (3, uid(&ids[0]))]
        );
    })
    .await;
}

#[tokio::test]
async fn pins_keep_former_members_attribution_and_follow_record_deletion() {
    both(assert_pin_cleanup).await;
}

async fn assert_pin_cleanup(fixture: &Fixture) {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let (member, _) = org_member(
        state,
        &TestCallerResolver::default(),
        owner,
        "former",
        &[SPACE],
    )
    .await;
    let pins = PinOps(state, owner);
    let entry = create_entry(fixture, "cleanup").await;
    let (task, other) = (
        fixture.task("Delete file").await,
        fixture.task("Delete task").await,
    );
    let file = create_file(fixture, &task).await;
    let other_file = create_file(fixture, &other).await;
    let member_pins = PinOps(state, &member);
    let refusal = member_pins.add(&entry.key, None).await.unwrap_err();
    assert_eq!(
        refusal.to_string(),
        "Only Owners and Admins of Team can pin."
    );
    assert_eq!(code(refusal), "access.role_not_allowed");
    change_space_member_role(state, owner, SPACE, "former", SpaceRole::Admin)
        .await
        .unwrap();
    let pinned = member_pins.add(&entry.key, None).await.unwrap();
    pins.add(&file.key, None).await.unwrap();
    pins.add(&other_file.key, None).await.unwrap();
    remove_space_member(
        state,
        owner,
        SPACE,
        "former",
        RemovalConfirmation::Confirmed,
    )
    .await
    .unwrap();
    assert_eq!(pins.list().await[0].pinned_by.name, pinned.pinned_by.name);
    assert_eq!(pins.list().await[0].pinned_by.id, uid(member.person_id()));

    assert_record_deletions(&pins, (&task, &file), (&other, &other_file), &entry).await;
}

async fn assert_record_deletions(
    pins: &PinOps<'_>,
    (task, file): (&CreatedTask, &AgentFileStore),
    (other, other_file): (&CreatedTask, &AgentFileStore),
    entry: &KnowledgeEntry,
) {
    let (state, owner) = (pins.0, pins.1);
    state
        .run_write(async |w| delete_agent_file(w, owner, target(task), &file.key).await)
        .await
        .unwrap();
    assert_eq!(
        page_targets(&pins.list().await),
        [(1, uid(&entry.id)), (2, uid(&other_file.file_id))]
    );
    state
        .run_write(async |w| delete_task(w, owner, target(other)).await)
        .await
        .unwrap();
    assert_eq!(page_targets(&pins.list().await), [(1, uid(&entry.id))]);
    let input = VersionedKnowledgeTarget::new(
        KnowledgeTarget::from_reference(entry.key.clone()).unwrap(),
        1,
    )
    .unwrap();
    state
        .run_write(async |w| delete_knowledge_entry(w, owner, SPACE, input).await)
        .await
        .unwrap();
    assert!(pins.list().await.is_empty());
    assert_eq!(
        code(pins.add(&entry.key, None).await.unwrap_err()),
        "not_found.generic"
    );
}

#[tokio::test]
async fn pins_writes_and_keyed_replay_respect_space_state() {
    both(assert_pin_space_state).await;
}

async fn assert_pin_space_state(fixture: &Fixture) {
    fixture.space().await;
    assert_pin_policy(fixture).await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let entry = create_entry(fixture, "replay").await;
    let other = create_entry(fixture, "remove").await;
    let add = prepare_pin_add(state, owner, SPACE, &entry.key, None)
        .await
        .unwrap();
    let key = pin_key(
        owner,
        add,
        ("POST", "/namespaces/{namespace}/spaces/{space}/pins"),
        Some(json!({"target": entry.key})),
    );
    let call = WriteCall {
        caller: owner,
        keyed: Some(&key),
        operation: WriteOperation::AddPin,
        target: CallTarget::Space(SPACE),
    };
    assert!(matches!(
        keyed_add(state, &call, &entry.key, add).await.unwrap(),
        Written::First(())
    ));
    let pins = PinOps(state, owner);
    pins.add(&other.key, None).await.unwrap();
    assert_keyed_move(state, owner, &entry.key).await;
    assert_eq!(replay_pin(state, owner, SPACE, add).await.unwrap().place, 2);
    assert_held_pin_writes(fixture, &pins, &entry.key).await;
    assert_keyed_remove(state, owner, &other.key).await;

    archive_space(state, owner, SPACE, true).await.unwrap();
    assert!(
        matches!(keyed_add(state, &call, &entry.key, add).await.unwrap(), Written::Repeated(outcome) if outcome.status == 201)
    );
    assert_eq!(replay_pin(state, owner, SPACE, add).await.unwrap().place, 1);
    assert_archived_refusals(&pins, &entry.key, &fixture.agent).await;
}

async fn assert_held_pin_writes(fixture: &Fixture, pins: &PinOps<'_>, record: &str) {
    let (state, owner) = (pins.0, pins.1);
    let unpinned = create_entry(fixture, "unpinned").await;
    let (outsider, _) = org_member(
        state,
        &TestCallerResolver::default(),
        owner,
        "outsider",
        &[],
    )
    .await;
    let scope = SpaceHoldScope::Space(space_id(fixture).await);
    hold_for_review(state, &owner.tenant_id, scope)
        .await
        .unwrap();
    let before = page_targets(&pins.list().await);
    for error in [
        pins.add(&unpinned.key, None).await.unwrap_err(),
        pins.move_to(record, 1).await.unwrap_err(),
        pins.remove(record).await.unwrap_err(),
    ] {
        let problem = error.problem().unwrap();
        assert_eq!(problem.code.code, "space.held");
        assert_eq!(problem.code.status, 409);
        assert_eq!(problem.detail, review_hold().sentence.english());
        assert_eq!(problem.reason.as_deref(), Some("review_required"));
    }
    let hidden = PinOps(state, &outsider);
    for error in [
        hidden.add(&unpinned.key, None).await.unwrap_err(),
        hidden.move_to(record, 1).await.unwrap_err(),
        hidden.remove(record).await.unwrap_err(),
    ] {
        let problem = error.problem().unwrap();
        assert_eq!(problem.code.code, "not_found.generic");
        assert_eq!(problem.code.status, 404);
        assert!(problem.reason.is_none());
    }
    assert_eq!(page_targets(&pins.list().await), before);
    change_space_hold(state, &owner.tenant_id, scope, None)
        .await
        .unwrap();
}

async fn assert_archived_refusals(pins: &PinOps<'_>, record: &str, agent: &Caller) {
    let (state, owner) = (pins.0, pins.1);
    assert_eq!(
        code(
            prepare_pin_add(state, owner, SPACE, "missing", None)
                .await
                .unwrap_err()
        ),
        "space.archived"
    );
    assert_eq!(
        code(
            prepare_pin_record(state, owner, SPACE, "F-999", WriteOperation::RemovePin)
                .await
                .unwrap_err()
        ),
        "space.archived"
    );
    assert_eq!(
        code(pins.add(record, None).await.unwrap_err()),
        "space.archived"
    );
    assert_eq!(
        code(pins.move_to(record, 1).await.unwrap_err()),
        "space.archived"
    );
    assert_eq!(
        code(pins.remove(record).await.unwrap_err()),
        "space.archived"
    );
    assert_eq!(
        code(PinOps(state, agent).add(record, None).await.unwrap_err()),
        "caller.person_only"
    );
}

pub(super) struct RefuseWrite(pub(super) WriteOperation);

impl CallerPolicy for RefuseWrite {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]

    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        if call.operation == CallOperation::Write(self.0)
            && call.space.is_some_and(|space| space.name == "Team")
        {
            return Box::pin(async {
                Ok(Allowance::Refused(
                    Refusal::builder()
                        .kind(RefusalKind::Rule)
                        .code("test.frozen")
                        .sentence(lorebay_messages::Message::verbatim(
                            "This space is frozen by host policy.",
                        ))
                        .build(),
                ))
            });
        }
        AllowAll.allow(tx, call)
    }
}

async fn assert_pin_policy(fixture: &Fixture) {
    let task = fixture.task("Pin policy").await;
    for operation in [
        WriteOperation::AddPin,
        WriteOperation::MovePin,
        WriteOperation::RemovePin,
    ] {
        let state = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseWrite(operation))),
            ..Gates::default()
        });
        let result = if operation == WriteOperation::AddPin {
            prepare_pin_add(&state, &fixture.person, SPACE, &task.key, None).await
        } else {
            prepare_pin_record(&state, &fixture.person, SPACE, "F-999", operation).await
        };
        assert_eq!(code(result.unwrap_err()), "test.frozen");
    }
}

async fn keyed_add(
    state: &LibraryState,
    call: &WriteCall<'_>,
    key: &str,
    ids: PinCallIds,
) -> anyhow::Result<Written<()>> {
    write_once(state, call.clone(), async |w| {
        add_pin(w, call.caller, SPACE, (key, None), Some(ids)).await?;
        Ok((
            (),
            RecordedOutcome::builder()
                .status(201u16)
                .result_ids(vec![ids.target_id])
                .build(),
        ))
    })
    .await
}

async fn assert_keyed_move(state: &LibraryState, owner: &Caller, record: &str) {
    let operation = WriteOperation::MovePin;
    let ids = prepare_pin_record(state, owner, SPACE, record, operation)
        .await
        .unwrap();
    let key = pin_key(
        owner,
        ids,
        (
            "POST",
            "/namespaces/{namespace}/spaces/{space}/pins/{record}/move",
        ),
        Some(json!({"place": 2})),
    );
    let call = WriteCall {
        caller: owner,
        keyed: Some(&key),
        operation,
        target: CallTarget::Space(SPACE),
    };
    for first in [true, false] {
        let outcome = keyed_move(state, call.clone(), record, 2, ids)
            .await
            .unwrap();
        assert_eq!(matches!(outcome, Written::First(())), first);
    }
    let pins = PinOps(state, owner);
    let order = page_targets(&pins.list().await);
    let changed_key = KeyedWrite {
        digest: RequestDigest::of(&key.call, &json!({"place": 1})).unwrap(),
        ..key.clone()
    };
    let retry = WriteCall {
        keyed: Some(&changed_key),
        ..call
    };
    assert!(
        keyed_move(state, retry, record, 1, ids)
            .await
            .is_err_and(|error| {
                matches!(
                    error.downcast_ref::<IdempotencyError>(),
                    Some(IdempotencyError::KeyReused)
                )
            })
    );
    assert_eq!(page_targets(&pins.list().await), order);
}

async fn keyed_move(
    state: &LibraryState,
    call: WriteCall<'_>,
    record: &str,
    place: i64,
    ids: PinCallIds,
) -> anyhow::Result<Written<()>> {
    let caller = call.caller;
    write_once(state, call, async |w| {
        let pin = move_pin(w, caller, SPACE, (record, place), Some(ids)).await?;
        assert_eq!(pin.place, place);
        Ok((
            (),
            RecordedOutcome::builder()
                .status(200u16)
                .result_ids(vec![ids.target_id])
                .build(),
        ))
    })
    .await
}

async fn assert_keyed_remove(state: &LibraryState, owner: &Caller, record: &str) {
    let operation = WriteOperation::RemovePin;
    let ids = prepare_pin_record(state, owner, SPACE, record, operation)
        .await
        .unwrap();
    let key = pin_key(
        owner,
        ids,
        (
            "DELETE",
            "/namespaces/{namespace}/spaces/{space}/pins/{record}",
        ),
        None,
    );
    let call = WriteCall {
        caller: owner,
        keyed: Some(&key),
        operation,
        target: CallTarget::Space(SPACE),
    };
    for first in [true, false] {
        let outcome = write_once(state, call.clone(), async |w| {
            remove_pin(w, owner, SPACE, record, Some(ids)).await?;
            Ok::<_, anyhow::Error>((
                (),
                RecordedOutcome::builder()
                    .status(200u16)
                    .result_ids(vec![])
                    .build(),
            ))
        })
        .await
        .unwrap();
        assert_eq!(matches!(outcome, Written::First(())), first);
        assert_eq!(
            prepare_pin_record(state, owner, SPACE, record, operation)
                .await
                .unwrap(),
            ids
        );
    }
    replay_pin_remove(state, owner, SPACE, ids).await.unwrap();
}

fn pin_key(
    owner: &Caller,
    ids: PinCallIds,
    (method, route): (&str, &str),
    body: Option<Value>,
) -> KeyedWrite {
    let call = RouteCall::builder()
        .method(method)
        .route(route)
        .tenant_id(Some(uid(&owner.tenant_id)))
        .object_ids(vec![ids.space_id, ids.target_id])
        .build();
    let digest = match body {
        Some(body) => RequestDigest::of(&call, &body).unwrap(),
        None => RequestDigest::route_only(&call).unwrap(),
    };
    KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(uid(owner.person_id())))
        .key(IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY).unwrap())
        .digest(digest)
        .call(call)
        .received_at(SystemTime::now())
        .build()
}

#[tokio::test]
async fn pins_hold_live_view_until_task_is_deleted() {
    both(assert_live_view_pin).await;
}

async fn assert_live_view_pin(fixture: &Fixture) {
    fixture.space().await;
    let space = space_id(fixture).await;
    let task = fixture.task("Live board").await;
    let entry = create_entry(fixture, "notes.md").await;
    let pins = PinOps(&fixture.state, &fixture.person);
    let path = format!(
        "/{}/{SPACE}/tasks/{}/live",
        fixture.person.tenant_id, task.key
    );
    let ids = prepare_pin_add(&fixture.state, &fixture.person, SPACE, &path, None)
        .await
        .unwrap();
    let pinned = pins.add(&path, None).await.unwrap();
    assert_eq!(pinned.target.kind, PinTargetKind::LiveView);
    assert_eq!(pinned.target.id, task.task_id.expose().as_str());
    assert_eq!(pinned.target.key, task.key);
    assert_eq!(pinned.target.name, "Live board");
    let listed = list_pins(
        &fixture.state,
        &fixture.person,
        SPACE,
        Some(PinTargetKind::LiveView),
        page(),
    )
    .await
    .unwrap();
    assert_eq!(listed.count, 1);
    assert_eq!(listed.items[0].target.id, task.task_id.expose().as_str());
    pins.add(&entry.id, None).await.unwrap();
    assert_eq!(pins.move_to(&task.key, 2).await.unwrap().place, 2);
    assert_live_view_visibility_and_delete(fixture, space, &task, &path, ids).await;
}

async fn assert_live_view_visibility_and_delete(
    fixture: &Fixture,
    space: Uuid,
    task: &CreatedTask,
    path: &str,
    ids: PinCallIds,
) {
    let pins = PinOps(&fixture.state, &fixture.person);
    let denied = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_task",
            space_id: Some(space.to_string()),
        })),
        ..Gates::default()
    });
    let hidden = list_pins(&denied, &fixture.person, SPACE, None, page())
        .await
        .unwrap();
    assert_eq!(hidden.count, 1);
    assert_eq!(hidden.items[0].target.kind, PinTargetKind::Entry);
    assert_eq!(
        replay_pin(&fixture.state, &fixture.person, SPACE, ids)
            .await
            .unwrap()
            .target
            .kind,
        PinTargetKind::LiveView
    );
    pins.remove(&task.key).await.unwrap();
    pins.add(path, None).await.unwrap();
    fixture
        .state
        .run_write(async |w| delete_task(w, &fixture.person, target(task)).await)
        .await
        .unwrap();
    let after = list_pins(
        &fixture.state,
        &fixture.person,
        SPACE,
        Some(PinTargetKind::LiveView),
        page(),
    )
    .await
    .unwrap();
    assert_eq!(after.count, 1);
    assert!(after.items.is_empty());
}
