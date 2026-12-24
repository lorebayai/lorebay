use lorebay_core::{
    ActorChannel, AgentIdentity, Caller, LayoutSave, LayoutWidget, LibraryState, NewSpace,
    SUGGESTIONS_SURFACE, SetupAgent, SetupCard, SetupCardChange, SpaceChanges, SpaceLayout,
    SpaceLayoutError, SpaceRole, add_space_member, change_space, change_space_layout,
    change_space_member_role_in, change_space_template, create_space, get_space_layout,
    hide_setup_card, read_space, restore_space_layout,
};
use sea_orm::{DatabaseTransaction, TransactionTrait};
use tokio::task::JoinHandle;
use uuid::Uuid;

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
        account_id: Some(caller.person_id.clone()),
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

async fn card(fixture: &Fixture, caller: &Caller) -> Option<SetupCard> {
    let layout = get_space_layout(&fixture.state, caller, "team", SPACE, "overview").await;
    layout.unwrap().setup_card
}

async fn hide(
    state: &LibraryState,
    caller: &Caller,
    change: SetupCardChange,
) -> Result<Option<SetupCard>, SpaceLayoutError> {
    let answer = state
        .run_write(async |write| hide_setup_card(write, caller, AT, change).await)
        .await?;
    Ok(answer.setup_card)
}

async fn viewer(fixture: &Fixture) -> Caller {
    let resolver = TestCallerResolver::default();
    let (vera, _) = org_member(&fixture.state, &resolver, &fixture.person, "vera", &[]).await;
    let role = SpaceRole::Viewer;
    add_space_member(&fixture.state, &fixture.person, SPACE, "vera", role)
        .await
        .unwrap();
    web(&vera)
}

async fn set_role(fixture: &Fixture, person: &str, role: SpaceRole) {
    fixture
        .state
        .run_write(async |write| {
            let to = (role, false);
            change_space_member_role_in(write, &fixture.person, SPACE, (person, None), to).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn hide_setup_card_hides_it_for_the_reader_alone_until_undone() {
    databases(async |fixture| {
        fixture.space().await;
        let bob = contributor(fixture).await;
        let vera = viewer(fixture).await;
        let hidden = SetupCardChange::default();

        let answer = hide(&fixture.state, &bob, hidden).await.unwrap();
        let unseen = hide(&fixture.state, &vera, hidden).await.unwrap();

        assert!(answer.unwrap().hidden);
        assert!(unseen.is_none());
        assert!(card(fixture, &bob).await.unwrap().hidden);
        assert!(!card(fixture, &web(&fixture.person)).await.unwrap().hidden);
        set_role(fixture, "vera", SpaceRole::Contributor).await;
        assert!(!card(fixture, &vera).await.unwrap().hidden);
        let undone = SetupCardChange {
            hidden: false,
            ..hidden
        };
        let answer = hide(&fixture.state, &bob, undone).await.unwrap();
        assert!(!answer.unwrap().hidden);
    })
    .await;
}

#[tokio::test]
async fn dismiss_setup_card_returns_role_not_allowed_when_caller_is_contributor() {
    databases(async |fixture| {
        fixture.space().await;
        let bob = contributor(fixture).await;
        let alice = web(&fixture.person);
        let state = fixture.state_with(Gates {
            surfaces: vec![SUGGESTIONS_SURFACE],
            ..Gates::default()
        });
        let dismiss = SetupCardChange {
            for_everyone: true,
            hidden: true,
        };

        let refused = hide(&state, &bob, dismiss).await.unwrap_err();

        let code = refused.problem().unwrap().code.code;
        assert_eq!(code, "access.role_not_allowed");
        hide(&state, &alice, dismiss).await.unwrap();
        let dismissed = card(fixture, &bob).await.unwrap().dismissed;
        assert_eq!(dismissed.unwrap().by.name, "alice");
        let undo = SetupCardChange {
            hidden: false,
            ..dismiss
        };
        let answer = hide(&state, &alice, undo).await.unwrap();
        assert!(answer.unwrap().dismissed.is_none());
        let off = hide(&fixture.state, &alice, dismiss).await.unwrap_err();
        let detail = off.problem().unwrap().detail;
        assert_eq!(detail, "This Lorebay server doesn't support suggestions.");
    })
    .await;
}

fn agent(sponsor: &Caller, name: &str) -> Caller {
    Caller {
        account_id: None,
        channel: None,
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: name.into(),
        }),
        ..sponsor.clone()
    }
}

async fn joins_wait(fixture: &Fixture, wait: bool) {
    let changes = SpaceChanges::new(None, None, None, Some(wait), None).unwrap();
    fixture
        .state
        .run_write(async |write| change_space(write, &fixture.person, SPACE, changes).await)
        .await
        .unwrap();
}

async fn other_space(fixture: &Fixture) {
    let new = NewSpace::new("Other".to_owned(), None).unwrap();
    fixture
        .state
        .run_write(async |write| create_space(write, &fixture.person, new).await)
        .await
        .unwrap();
    let role = SpaceRole::Contributor;
    add_space_member(&fixture.state, &fixture.person, "other", "bob", role)
        .await
        .unwrap();
}

async fn named(fixture: &Fixture, caller: &Caller) -> Option<SetupAgent> {
    card(fixture, caller).await.unwrap().agent
}

#[tokio::test]
async fn setup_card_names_the_readers_agent_here_before_one_elsewhere() {
    databases(async |fixture| {
        fixture.space().await;
        let bob = contributor(fixture).await;
        other_space(fixture).await;
        joins_wait(fixture, true).await;
        fixture.join_agent(&agent(&bob, "Waiting"), SPACE).await;
        // A teammate's agent is here, and the reader's own has only asked.
        assert!(named(fixture, &bob).await.is_none());
        joins_wait(fixture, false).await;

        fixture.join_agent(&agent(&bob, "Harbor"), "other").await;
        let elsewhere = named(fixture, &bob).await.unwrap();
        let quay = agent(&bob, "Quay");
        fixture.join_agent(&quay, SPACE).await;
        fixture.join_agent(&agent(&bob, "Cove"), "other").await;

        assert_eq!((elsewhere.name.as_str(), elsewhere.here), ("Harbor", false));
        let found = named(fixture, &bob).await.unwrap();
        assert_eq!(found.id.to_string(), quay.agent.unwrap().id);
        assert!(found.here);
    })
    .await;
}
