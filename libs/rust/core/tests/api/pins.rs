use chrono::Utc;
use lorebay_core::{
    Caller, KnowledgeWriteOutcome, NewKnowledgeEntry, SpaceRole, add_space_member,
    create_knowledge_entry, delete_task, list_pins, pin_purge_functions, resolve_space,
};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, PurgeClass, PurgeRequest, PurgeStep, Scope, ScopeKind,
    erase,
};
use sea_orm::sea_query::{Alias, Asterisk, Expr, Func, Order, Query};
use sea_orm::{ConnectionTrait, TransactionTrait};
use uuid::Uuid;

use super::helpers::{
    Fixture, SPACE, TestCallerResolver, new_space, next_pid, org_member, page, target, uid,
    with_postgres, with_sqlite,
};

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
    seed_pins(
        fixture,
        space,
        (1..=253).map(|place| {
            let id = Uuid::now_v7();
            let outer = if matches!(place, 2 | 4) { removed } else { id };
            (place, "link", id, outer)
        }),
    )
    .await;
    let record = Scope {
        kind: ScopeKind::Record,
        id: removed,
    };
    tombstone(fixture, space, record).await;
    assert!(purge(fixture, &record, "core.pins", None).await.done);
    assert_eq!(pin_places(fixture).await, (1..=251).collect::<Vec<_>>());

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
    assert_eq!(pin_places(fixture).await.len(), 1);
    assert_eq!(count(fixture, "space_pin_lock").await, 251);
    assert!(
        purge(fixture, &scope, "core.pins", step.last_key.as_deref())
            .await
            .done
    );
    assert!(pin_places(fixture).await.is_empty());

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
    assert_eq!(error.code(), "space.not_found");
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

async fn space_id(fixture: &Fixture) -> Uuid {
    fixture
        .state
        .run_server_read::<_, anyhow::Error>(async |handle| {
            let space = resolve_space(handle.transaction(), &fixture.person, SPACE).await?;
            Ok(uid(&space.id))
        })
        .await
        .unwrap()
}

async fn tombstone(fixture: &Fixture, space: Uuid, scope: Scope) {
    let erasure = Erasure {
        scope,
        tenant_id: Some(uid(&fixture.person.tenant_id)),
        space_id: (scope.kind != ScopeKind::Tenant).then_some(space),
        cause: ErasureCause::Erasure,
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
    pins: impl IntoIterator<Item = (i64, &'static str, Uuid, Uuid)>,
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
    for (place, kind, id, outer) in pins {
        insert
            .values([
                Uuid::now_v7().into(),
                tenant.into(),
                space.into(),
                kind.into(),
                id.into(),
                outer.into(),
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

async fn pin_places(fixture: &Fixture) -> Vec<i64> {
    let place = Alias::new("place");
    fixture
        .database
        .query_all(
            Query::select()
                .column(place.clone())
                .from(Alias::new("space_pin"))
                .order_by(place, Order::Asc),
        )
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.try_get_by_index(0).unwrap())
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
    let entry = fixture
        .state
        .run_write(async |write| {
            let input = NewKnowledgeEntry::new(
                "runbooks/restore".to_owned(),
                Some("Restore".to_owned()),
                "How to restore the workspace.".to_owned(),
                "Restore from the backup.".to_owned(),
            )
            .unwrap();
            create_knowledge_entry(write, &fixture.person, SPACE, input).await
        })
        .await
        .unwrap();
    let entry = match entry {
        KnowledgeWriteOutcome::Direct(entry) => Some(entry.entry),
        KnowledgeWriteOutcome::Proposed(_) => None,
    }
    .unwrap();
    let space = space_id(fixture).await;
    seed_locks(fixture, &[space]).await;
    let id = uid(&entry.id);
    seed_pins(fixture, space, [(1, "entry", id, id)]).await;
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
