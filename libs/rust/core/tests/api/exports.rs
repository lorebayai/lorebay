use lorebay_core::{ExportRead, ExportScope, Position, create_export_in, get_export, read_events};

use super::helpers::{Fixture, SPACE, with_postgres, with_sqlite};

#[tokio::test]
async fn create_export_refuses_second_while_running() {
    with_sqlite(async |fixture, _| assert_one_running(fixture).await).await;
    with_postgres(assert_one_running).await;
}

async fn assert_one_running(fixture: &Fixture) {
    fixture.space().await;
    let scope = ExportScope::Space(SPACE);
    let first = fixture
        .state
        .run_write(async |write| create_export_in(write, &fixture.person, scope).await)
        .await
        .unwrap();
    let refusal = fixture
        .state
        .run_write(async |write| create_export_in(write, &fixture.person, scope).await)
        .await
        .unwrap_err()
        .problem()
        .unwrap();
    assert_eq!(refusal.code.code, "export.running");
    assert_eq!(refusal.code.status, 409);
    assert_eq!(refusal.code.exit_code, 1);
    assert!(refusal.detail.contains("started by alice"));
    assert!(
        refusal
            .detail
            .ends_with(&format!(" at {}.", first.started_at.0.format("%H:%M")))
    );
    let newest = get_export(&fixture.state, &fixture.person, ExportRead::Scope(scope))
        .await
        .unwrap();
    assert_eq!(newest.id, first.id);

    let events = read_events(&fixture.database, Position::START, 1_000)
        .await
        .unwrap();
    let created = events
        .iter()
        .filter(|event| event.kind == "export.created")
        .collect::<Vec<_>>();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].refs.record.as_ref().unwrap().id, first.id);
    assert_eq!(created[0].metadata["scope"], "space");
}
