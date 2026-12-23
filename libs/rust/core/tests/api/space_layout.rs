use lorebay_core::{
    ActorChannel, Caller, LayoutSave, LayoutWidget, SpaceAccessError, SpaceError, SpaceLayout,
    SpaceLayoutError, SpaceRole, add_space_member, archive_space, change_space_layout,
    change_space_member_role_in, change_space_template, delete_space_in, get_space_layout,
    read_space, restore_space_layout,
};
use sea_orm::sea_query::{Alias, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::JoinHandle;

use super::helpers::{
    Fixture, Gates, SPACE, TestCallerResolver, next_pid, org_member, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;

const AT: (&str, &str) = ("team", SPACE);
const BALANCED: [(&str, &str); 6] = [
    ("goals", "m"),
    ("deadlines", "s"),
    ("waiting_on_people", "m"),
    ("since_you_looked", "s"),
    ("at_work_now", "m"),
    ("feed", "s"),
];

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_postgres(async |fixture| run(fixture).await).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

fn web(caller: &Caller) -> Caller {
    Caller {
        channel: Some(ActorChannel::Web),
        ..caller.clone()
    }
}

async fn contributor(fixture: &Fixture) -> Caller {
    let resolver = TestCallerResolver::default();
    let (bob, _) = org_member(&fixture.state, &resolver, &fixture.person, "bob", &[SPACE]).await;
    web(&bob)
}

fn one_widget() -> Vec<LayoutWidget> {
    vec![LayoutWidget {
        instance_id: None,
        kind: "goals".into(),
        size: "l".into(),
        filters: Default::default(),
    }]
}

fn drawn(layout: &SpaceLayout) -> Vec<(&str, &str)> {
    let widgets = layout.widgets.iter();
    widgets
        .map(|widget| (widget.kind.as_str(), widget.size.as_str()))
        .collect()
}

async fn save(
    fixture: &Fixture,
    caller: &Caller,
    revision: i64,
) -> Result<SpaceLayout, SpaceLayoutError> {
    let save = LayoutSave::builder()
        .revision(revision)
        .widgets(one_widget())
        .build();
    fixture
        .state
        .run_write(async |write| change_space_layout(write, caller, AT, save).await)
        .await
}

#[tokio::test]
async fn change_space_layout_is_read_by_members() {
    databases(async |fixture| {
        fixture.space().await;
        let bob = contributor(fixture).await;

        save(fixture, &web(&fixture.person), 0).await.unwrap();

        let layout = get_space_layout(&fixture.state, &bob, "team", SPACE, "overview").await;
        let layout = layout.unwrap();
        assert_eq!(drawn(&layout), [("goals", "l")]);
        assert_eq!(layout.revision, 1);
        assert_eq!(layout.saved_by.unwrap().name, "alice");
    })
    .await;
}

#[tokio::test]
async fn change_space_layout_returns_role_not_allowed_when_caller_is_contributor() {
    databases(async |fixture| {
        fixture.space().await;
        let bob = contributor(fixture).await;

        let error = save(fixture, &bob, 0).await.unwrap_err();

        let code = error.problem().unwrap().code.code;
        assert_eq!(code, "access.role_not_allowed");
    })
    .await;
}

#[tokio::test]
async fn get_space_layout_returns_not_found_for_another_organization() {
    databases(async |fixture| {
        fixture.space().await;
        let other = web(&other_tenant(fixture).await);
        let theirs = read_space(&fixture.state, &fixture.person, SPACE).await;
        let theirs = theirs.unwrap().id;

        let layout = get_space_layout(&fixture.state, &other, "other", &theirs, "overview").await;

        let code = layout.unwrap_err().problem().unwrap().code.code;
        assert_eq!(code, "not_found.generic");
    })
    .await;
}

#[tokio::test]
async fn change_space_template_replaces_widgets_with_the_templates() {
    databases(async |fixture| {
        fixture.space().await;
        let alice = web(&fixture.person);
        save(fixture, &alice, 0).await.unwrap();

        let layout = fixture
            .state
            .run_write(async |write| {
                change_space_template(write, &alice, AT, ("knowledge_hub", 1)).await
            })
            .await
            .unwrap();

        let hub = [
            ("knowledge_health", "l"),
            ("waiting_on_people", "m"),
            ("feed", "s"),
            ("pinned", "m"),
            ("latest_results", "s"),
        ];
        assert_eq!(drawn(&layout), hub);
        assert_eq!(layout.template.as_deref(), Some("knowledge_hub"));
    })
    .await;
}

#[tokio::test]
async fn restore_space_layout_returns_the_templates_widgets() {
    databases(async |fixture| {
        fixture.space().await;
        let alice = web(&fixture.person);
        save(fixture, &alice, 0).await.unwrap();

        let layout = fixture
            .state
            .run_write(async |write| restore_space_layout(write, &alice, AT, ("overview", 1)).await)
            .await
            .unwrap();

        assert_eq!(drawn(&layout), BALANCED);
        assert_eq!(layout.revision, 2);
    })
    .await;
}

#[tokio::test]
async fn change_space_layout_returns_layout_changed_when_revision_is_stale() {
    databases(async |fixture| {
        fixture.space().await;
        let alice = web(&fixture.person);
        save(fixture, &alice, 0).await.unwrap();

        let error = save(fixture, &alice, 0).await.unwrap_err();

        assert!(
            matches!(error, SpaceLayoutError::LayoutChanged { revision: 1, .. }),
            "{error}"
        );
    })
    .await;
}

/// Starts a save on a connection of its own, and returns once it waits for a lock.
async fn save_until_blocked(
    fixture: &Fixture,
    caller: Caller,
) -> JoinHandle<Result<SpaceLayout, SpaceLayoutError>> {
    let (state, mut pid) = fixture.state_reporting_pid();
    let saving = tokio::spawn(async move {
        let save = LayoutSave::builder()
            .revision(0)
            .widgets(one_widget())
            .build();
        state
            .run_write(async |write| change_space_layout(write, &caller, AT, save).await)
            .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    saving
}

async fn lead(fixture: &Fixture) -> Caller {
    let resolver = TestCallerResolver::default();
    let (bob, _) = org_member(&fixture.state, &resolver, &fixture.person, "bob", &[]).await;
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Admin,
    )
    .await
    .unwrap();
    web(&bob)
}

#[tokio::test]
async fn change_space_layout_returns_role_not_allowed_when_lead_is_demoted_while_it_waits() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let bob = lead(fixture).await;
        let demotion = fixture.database.begin().await.unwrap();
        demote(fixture, &demotion).await;

        let saving = save_until_blocked(fixture, bob).await;
        demotion.commit().await.unwrap();

        let code = saving.await.unwrap().unwrap_err().problem().unwrap().code;
        assert_eq!(code.code, "access.role_not_allowed");
    })
    .await;
}

async fn demote(fixture: &Fixture, transaction: &DatabaseTransaction) {
    fixture
        .state
        .run_write_in_transaction(transaction, async |write| {
            let role = (SpaceRole::Contributor, false);
            change_space_member_role_in(write, &fixture.person, SPACE, ("bob", None), role).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn change_space_layout_ends_without_deadlock_when_the_space_is_being_deleted() {
    with_postgres(async |fixture| {
        fixture.space().await;
        archive_space(&fixture.state, &fixture.person, SPACE, true)
            .await
            .unwrap();
        // The deletion stops on these rows while it holds the organization's row.
        let members = fixture.database.begin().await.unwrap();
        let mut rows = Query::select();
        rows.column(Alias::new("id")).from(Alias::new("member"));
        members.query_all(rows.lock_exclusive()).await.unwrap();
        let deleting = delete_until_blocked(fixture).await;

        let saving = save_until_blocked(fixture, web(&fixture.person)).await;
        members.commit().await.unwrap();

        deleting.await.unwrap().unwrap();
        let error = saving.await.unwrap().unwrap_err();
        assert!(
            matches!(error, SpaceLayoutError::Access(SpaceAccessError::NotFound)),
            "{error:?}"
        );
    })
    .await;
}

async fn delete_until_blocked(fixture: &Fixture) -> JoinHandle<Result<(), SpaceError>> {
    let (report_pid, mut pid) = unbounded_channel();
    let state = fixture.state_with(Gates {
        report_pid: Some(report_pid),
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        ..Gates::default()
    });
    let person = fixture.person.clone();
    let deleting = tokio::spawn(async move {
        state
            .run_write(async |write| {
                delete_space_in(write, &person, SPACE, true, Some("Team")).await
            })
            .await
            .map(drop)
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    deleting
}
