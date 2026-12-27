use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, Caller, CallerPolicy, LinkKind, LinkReadError,
    PersonDetails, Refusal, RefusalKind, RequestForm, TenantKind, WriteOperation, add_person,
    find_link, read_browser_link, read_person_request_in_namespace,
};
use lorebay_messages::Message;
use sea_orm::DatabaseTransaction;

use super::host_kinds::{ask_outside, registered};
use super::{submit, with_postgres, with_sqlite};
use crate::helpers::{Fixture, Gates, RefuseRead};

struct HideOpenSpaces;

impl CallerPolicy for HideOpenSpaces {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.allow(transaction, call)
    }

    fn sees_open_spaces<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async { Ok(false) })
    }
}

struct RefuseJoin;

impl CallerPolicy for RefuseJoin {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'_>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let refused = matches!(
            call.operation,
            CallOperation::Write(WriteOperation::JoinSpace)
        );
        Box::pin(async move {
            if refused {
                Ok(Allowance::Refused(
                    Refusal::builder()
                        .kind(RefusalKind::Rule)
                        .code("test.join_refused")
                        .sentence(Message::verbatim("Join is refused by the Host."))
                        .build(),
                ))
            } else {
                Ok(Allowance::Allowed)
            }
        })
    }
}

async fn second_org_person(fixture: &Fixture) -> Caller {
    let person_id = uuid::Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &person_id,
                PersonDetails::new("bob".to_owned(), "Bob".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    Caller {
        person_id,
        ..fixture.person.clone()
    }
}

async fn request_token(state: &lorebay_core::LibraryState, caller: &Caller, id: &str) -> String {
    let read = read_person_request_in_namespace(state, caller, id)
        .await
        .unwrap();
    read.details
        .short_link
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .1
        .to_owned()
}

#[tokio::test]
async fn read_browser_link_respects_policy_gates_for_open_space_offer() {
    with_postgres(async |fixture| check_policy_gates(fixture).await).await;
    with_sqlite(async |fixture, _| check_policy_gates(fixture).await).await;
}

async fn check_policy_gates(fixture: &Fixture) {
    fixture.space().await;
    let bob = second_org_person(fixture).await;
    let submitted = submit(&fixture.state, &fixture.person, "Open request")
        .await
        .unwrap();
    let token = request_token(
        &fixture.state,
        &fixture.person,
        &submitted.person_request.details.id,
    )
    .await;
    let found = fixture
        .state
        .run_server_read(async |handle| {
            find_link(handle.transaction(), &token)
                .await
                .map_err(anyhow::Error::new)
        })
        .await
        .unwrap()
        .unwrap();

    let allowed = read_browser_link(
        &fixture.state,
        &bob,
        (&found, &token),
        LinkKind::Request,
        None,
    )
    .await
    .unwrap();
    assert_eq!(allowed["kind"], "space");
    assert_eq!(allowed["join_offer"], true);

    for policy in [
        Arc::new(RefuseRead {
            operation: "get_link",
            space_id: None,
        }) as Arc<dyn CallerPolicy>,
        Arc::new(RefuseJoin),
        Arc::new(HideOpenSpaces),
    ] {
        let state = fixture.state_with(Gates {
            caller_policy: Some(policy),
            ..Gates::default()
        });
        let err = read_browser_link(&state, &bob, (&found, &token), LinkKind::Request, None)
            .await
            .unwrap_err();
        assert!(matches!(err, LinkReadError::NotFound));
    }
}

#[tokio::test]
async fn read_browser_link_never_offers_join_for_request_outside_any_space() {
    with_postgres(async |fixture| check_outside_request(fixture).await).await;
    with_sqlite(async |fixture, _| check_outside_request(fixture).await).await;
}

async fn check_outside_request(fixture: &Fixture) {
    fixture.space().await;
    let (state, _) = registered(fixture, RequestForm::Approval);
    let bob = second_org_person(fixture).await;
    let id = ask_outside(&state, &fixture.agent, &fixture.person)
        .await
        .unwrap();
    let token = request_token(&state, &fixture.person, &id).await;
    let found = state
        .run_server_read(async |handle| {
            find_link(handle.transaction(), &token)
                .await
                .map_err(anyhow::Error::new)
        })
        .await
        .unwrap()
        .unwrap();
    let direct = read_browser_link(&state, &bob, (&found, &token), LinkKind::Request, None)
        .await
        .unwrap();
    assert_eq!(direct["kind"], "request");
    assert_eq!(direct["id"], id);
    assert!(direct["space"].is_null());
    assert!(direct.get("join_offer").is_none());
    let refused = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_link",
            space_id: None,
        })),
        ..Gates::default()
    });
    let err = read_browser_link(&refused, &bob, (&found, &token), LinkKind::Request, None)
        .await
        .unwrap_err();
    assert!(matches!(err, LinkReadError::NotFound));
    let other_agent = fixture.agent_named(&bob, "Other").await;
    let err = read_browser_link(
        &state,
        &other_agent,
        (&found, &token),
        LinkKind::Request,
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, LinkReadError::NotFound));
}
