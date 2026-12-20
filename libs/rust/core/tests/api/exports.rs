use std::sync::Arc;
use std::time::SystemTime;

use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    CallTarget, Caller, CallerResolver, Export, ExportRead, ExportScope, FreshAsk, LibraryState,
    Position, WriteCall, WriteOperation, Written, create_export_in, get_export, read_events,
    read_space, write_once,
};
use lorebay_http::{
    IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest, RouteCall,
};
use sea_orm::DatabaseTransaction;
use serde_json::json;
use uuid::Uuid;

use super::helpers::{Fixture, Gates, SPACE, state, with_postgres, with_sqlite};

#[tokio::test]
async fn create_export_refuses_second_while_running() {
    with_sqlite(async |fixture, _| assert_one_running(fixture).await).await;
    with_postgres(assert_one_running).await;
}

async fn assert_one_running(fixture: &Fixture) {
    fixture.space().await;
    let state = state(
        fixture.database.clone(),
        Gates {
            caller: Some(Arc::new(FreshPerson)),
            ..Gates::default()
        },
    );
    let space = read_space(&state, &fixture.person, SPACE).await.unwrap();
    let scope = ExportScope::Space(SPACE);
    let first = start_export(&state, &fixture.person, &space.id)
        .await
        .unwrap();
    let refusal = start_export(&state, &fixture.person, &space.id)
        .await
        .unwrap_err()
        .downcast::<lorebay_core::ExportError>()
        .unwrap()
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

async fn start_export(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> anyhow::Result<Export> {
    let route = RouteCall::builder()
        .method("POST")
        .route("/namespaces/{namespace}/exports")
        .tenant_id(Uuid::parse_str(&caller.tenant_id)?)
        .object_ids([Uuid::parse_str(space)?])
        .build();
    let keyed = KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(Uuid::parse_str(
            caller.person_id(),
        )?))
        .key(IdempotencyKey::parse(&Uuid::now_v7().to_string()).unwrap())
        .digest(RequestDigest::of(&route, &json!({"space": SPACE}))?)
        .call(route)
        .received_at(SystemTime::now())
        .build();
    let call = WriteCall {
        caller,
        keyed: Some(&keyed),
        operation: WriteOperation::CreateExport,
        target: CallTarget::Space(space),
    };
    let result = write_once(state, call, async |write| {
        let export =
            create_export_in(write, caller, ExportScope::Space(space), Some(&keyed)).await?;
        let outcome = RecordedOutcome::builder()
            .status(201_u16)
            .result_ids([export.id])
            .build();
        Ok::<_, anyhow::Error>((export, outcome))
    })
    .await?;
    let Written::First(export) = result else {
        anyhow::bail!("a new key must run the export operation");
    };
    Ok(export)
}

struct FreshPerson;

impl CallerResolver for FreshPerson {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    fn require_fresh_sign_in_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
        _ask: FreshAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
