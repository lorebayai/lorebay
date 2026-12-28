use lorebay_core::{
    ActorChannel, Caller, FIGURES_SURFACE, LayoutSave, LayoutWidget, LibraryState,
    RETURNED_FAILED_SURFACE, SUGGESTIONS_SURFACE, SetupCard, SetupCardChange, SpaceLayout,
    SpaceLayoutError, SpaceRole, add_space_member, change_space_layout,
    change_space_member_role_in, change_space_template, get_space_layout, hide_setup_card,
    read_space, restore_space_layout,
};
use lorebay_types::Surface;

use super::helpers::{
    Fixture, Gates, SPACE, TestCallerResolver, org_member, with_postgres, with_sqlite,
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

async fn pick_template(
    state: &LibraryState,
    caller: &Caller,
    template: &str,
    revision: i64,
) -> SpaceLayout {
    state
        .run_write(async |write| {
            change_space_template(write, caller, AT, (template, revision)).await
        })
        .await
        .unwrap()
}

fn state_with_surfaces(fixture: &Fixture, surfaces: Vec<Surface>) -> LibraryState {
    fixture.state_with(Gates {
        surfaces,
        ..Gates::default()
    })
}

#[tokio::test]
async fn change_space_template_goal_push_substitutes_feed_without_figures() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let alice = web(&fixture.person);
        let all_on = state_with_surfaces(fixture, vec![FIGURES_SURFACE, RETURNED_FAILED_SURFACE]);

        let with_figures = pick_template(&all_on, &alice, "goal_push", 0).await;
        let without_figures = pick_template(&fixture.state, &alice, "goal_push", 1).await;

        let expected_on = [
            ("goals", "l"),
            ("waiting_on_people", "m"),
            ("since_you_looked", "s"),
            ("deadlines", "m"),
            ("agent_spend", "s"),
            ("latest_results", "l"),
        ];
        let expected_off = [
            ("goals", "l"),
            ("waiting_on_people", "m"),
            ("since_you_looked", "s"),
            ("deadlines", "m"),
            ("feed", "s"),
            ("latest_results", "l"),
        ];
        assert_eq!(drawn(&with_figures), expected_on);
        assert_eq!(drawn(&without_figures), expected_off);
    })
    .await;
}

#[tokio::test]
async fn change_space_template_operations_keeps_rows_full_across_gates() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let alice = web(&fixture.person);
        let all_on = state_with_surfaces(fixture, vec![FIGURES_SURFACE, RETURNED_FAILED_SURFACE]);
        let figures_only = state_with_surfaces(fixture, vec![FIGURES_SURFACE]);

        let full = pick_template(&all_on, &alice, "operations", 0).await;
        let no_returned = pick_template(&figures_only, &alice, "operations", 1).await;
        let no_figures = pick_template(&fixture.state, &alice, "operations", 2).await;

        assert_eq!(
            drawn(&full),
            [
                ("at_work_now", "l"),
                ("goals", "m"),
                ("returned_and_failed", "s"),
                ("agent_spend", "m"),
                ("latest_results", "s"),
            ]
        );
        assert_eq!(
            drawn(&no_returned),
            [
                ("at_work_now", "l"),
                ("goals", "m"),
                ("feed", "s"),
                ("agent_spend", "m"),
                ("latest_results", "s"),
            ]
        );
        assert_eq!(
            drawn(&no_figures),
            [
                ("at_work_now", "l"),
                ("goals", "m"),
                ("latest_results", "s")
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn restore_space_layout_matches_operations_template_for_released_gates() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let alice = web(&fixture.person);
        let all_on = state_with_surfaces(fixture, vec![FIGURES_SURFACE, RETURNED_FAILED_SURFACE]);
        pick_template(&fixture.state, &alice, "operations", 0).await;

        let restored = all_on
            .run_write(async |write| restore_space_layout(write, &alice, AT, ("overview", 1)).await)
            .await
            .unwrap();

        assert_eq!(
            drawn(&restored),
            [
                ("at_work_now", "l"),
                ("goals", "m"),
                ("returned_and_failed", "s"),
                ("agent_spend", "m"),
                ("latest_results", "s"),
            ]
        );
        assert_eq!(restored.revision, 2);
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
