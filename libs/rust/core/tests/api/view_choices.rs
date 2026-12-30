use lorebay_core::{
    ActorChannel, LIVE_VIEW_SURFACE, LiveViewChange, LiveViewChoice, LiveViewMode, LiveViewZoom,
    TwinOrder, change_view_choice, get_view_choice,
};
use uuid::Uuid;

use super::helpers::{Fixture, Gates, TestCallerResolver, org_member, with_postgres, with_sqlite};

#[tokio::test]
async fn change_view_choice_keeps_each_persons_own_values() {
    with_postgres(assert_view_choices).await;
    with_sqlite(async |fixture, _| assert_view_choices(fixture).await).await;
}

async fn assert_view_choices(fixture: &Fixture) {
    let state = fixture.state_with(Gates {
        surfaces: [LIVE_VIEW_SURFACE].into(),
        ..Gates::default()
    });
    let mut person = fixture.person.clone();
    person.channel = Some(ActorChannel::Web);
    person.account_id = Some(Uuid::now_v7().to_string());
    let namespace = person.tenant_id.clone();

    let defaults = get_view_choice(&state, &person, &namespace).await.unwrap();
    assert_eq!(defaults, LiveViewChoice::default());
    assert_eq!(defaults.view, LiveViewMode::Outline);

    let change = LiveViewChange::builder()
        .view(Some(LiveViewMode::Canvas))
        .twin_order(Some(TwinOrder::Oldest))
        .zoom(None)
        .build();
    let saved = state
        .run_write(async |write| change_view_choice(write, &person, &namespace, change).await)
        .await
        .unwrap();
    assert_eq!(
        saved,
        LiveViewChoice {
            view: LiveViewMode::Canvas,
            twin_order: TwinOrder::Oldest,
            zoom: LiveViewZoom::Chapters,
        }
    );
    assert_eq!(
        get_view_choice(&state, &person, &namespace).await.unwrap(),
        saved
    );

    let (mut other, _) = org_member(
        &state,
        &TestCallerResolver::default(),
        &fixture.person,
        "other",
        &[],
    )
    .await;
    other.channel = Some(ActorChannel::Web);
    assert_eq!(
        get_view_choice(&state, &other, &namespace).await.unwrap(),
        LiveViewChoice::default()
    );

    let error = get_view_choice(&state, &fixture.agent, &namespace)
        .await
        .unwrap_err();
    assert_eq!(error.problem().unwrap().code.code, "caller.browser_only");
}
