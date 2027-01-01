use anyhow::{Context, Result, ensure};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{AuthKind, RunningServer, TwoTenants};

use super::archived::{
    PERSON_WRITES, ask_approval, erase_seed_entry, mark_seed_task, person_body,
    remove_seed_comment, state_change,
};
use super::mcp::{arguments, rpc, tool};
use super::routes::{Target, confirmed_write, created, problem, read};
use super::{Ledger, text};

const SPACE: &str = "/v1/namespaces/{namespace}/spaces/{space}";
const REASON: &str = "review_required";
const SENTENCE: &str = "The reason is recorded as review_required.";

pub(super) async fn run(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    tenant_wide: bool,
    ledger: &mut Ledger,
) -> Result<()> {
    let path = target.path(SPACE)?;
    let bob = add_waiter(server, fixture, target, &path).await?;
    let approval = ask_approval(server, target, &bob).await?;
    // An agent reaches the space hold only on a request that waits on its own sponsor.
    let own = ask_approval(server, target, &target.person_id).await?;
    let request = format!("{path}/requests/{}", text(&approval, "id")?);
    let space = Uuid::parse_str(text(&target.space, "id")?)?;
    let scope = (!tenant_wide).then_some(space);
    let joiner = server
        .host
        .mint_token(&target.owner, &target.namespace, AuthKind::AgentSignIn)
        .await?;
    let pins = format!("{path}/pins");
    let key = Uuid::now_v7().to_string();
    let add_pin = || {
        server
            .request(Method::POST, &pins, Some(&target.owner.browser))
            .header("Idempotency-Key", &key)
            .json(&person_body("AddPin", fixture, target))
            .send()
    };
    let pinned = created(add_pin().await?).await?;
    server
        .host
        .set_space_hold(&target.namespace.id, scope, Some(REASON))
        .await?;
    let held = read(server, &path, &target.owner.browser).await?;
    ensure!(held["held"] == true, "the space read shows an open hold");
    let session = tool(
        server, &target.namespace, &target.agent, "get_session_start",
        json!({"space_id":target.space["id"], "agent_id":target.agent_id, "session_id":"hold-review"}),
    ).await?;
    ensure!(session["space"]["hold"]["sentence"] == SENTENCE);
    for operation in ["BindAgentSession", "RecordSpaceContextDelivery"] {
        ledger.insert(format!("case held_{operation}"));
    }
    let before = target.space_snapshot(server).await?;
    ensure!(created(add_pin().await?).await? == pinned);
    let missing_pin = || {
        server
            .request(Method::POST, &pins, Some(&target.owner.browser))
            .json(&json!({"target":"K-999"}))
    };
    assert_hold_refusal(missing_pin().send().await?).await?;
    assert_hold_refusal(
        missing_pin()
            .header("Idempotency-Key", Uuid::now_v7().to_string())
            .send()
            .await?,
    )
    .await?;
    refused_person_writes(server, fixture, target, &request, ledger).await?;
    refused_mcp(server, target, (&joiner, &own), ledger).await?;
    ensure!(
        target.space_snapshot(server).await? == before,
        "held calls changed the space"
    );
    finish_held_space(server, fixture, target, (&request, scope), ledger).await
}

async fn finish_held_space(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    (request, scope): (&str, Option<Uuid>),
    ledger: &mut Ledger,
) -> Result<()> {
    let path = target.path(SPACE)?;
    remove_seed_comment(server, target).await?;
    ledger.insert("case held_RemoveComment".into());
    erase_seed_entry(server, target).await?;
    ledger.insert("case held_EraseKnowledge".into());
    mark_seed_task(server, target).await?;
    ledger.insert("case held_MarkSeen".into());
    let remove = format!("{path}/members/{}", fixture.bob.username);
    confirmed_write(
        server,
        &target.owner.browser,
        Method::DELETE,
        &remove,
        json!({}),
    )
    .await?
    .error_for_status()?;
    let request = read(server, request, &target.owner.browser).await?;
    ensure!(
        request["waits_on"]["id"] == target.person_id,
        "the removing lead takes over the request"
    );
    ledger.insert("case held_RemoveMember".into());
    state_change(server, target, "archive", "archived").await?;
    ledger.insert("case held_ArchiveSpace".into());
    server
        .host
        .set_space_hold(&target.namespace.id, scope, None)
        .await
}

async fn add_waiter(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    path: &str,
) -> Result<String> {
    server
        .request(
            Method::POST,
            &format!("{path}/members"),
            Some(&target.owner.browser),
        )
        .json(&json!({"person":fixture.bob.username, "role":"admin"}))
        .send()
        .await?
        .error_for_status()?;
    let members = read(
        server,
        &target.path("/v1/namespaces/{namespace}/people")?,
        &target.owner.browser,
    )
    .await?;
    let bob = members["items"]
        .as_array()
        .context("member list")?
        .iter()
        .find(|row| row["username"] == fixture.bob.username)
        .context("waiter membership")?;
    Ok(text(bob, "id")?.to_owned())
}

fn checked_person_operation(operation: &str) -> bool {
    matches!(
        operation,
        "ChangeSpace"
            | "AttachKnowledge"
            | "AskSponsor"
            | "RotateJoinCode"
            | "AddPin"
            | "MovePin"
            | "RemovePin"
            | "ChangeSpaceLayout"
            | "ChangeSpaceTemplate"
            | "RestoreSpaceLayout"
            | "HideSetupCard"
            | "DismissSetupCard"
            | "NotMeKnowledge"
            | "UpToDateKnowledge"
            | "DismissKnowledge"
            | "ViewKnowledge"
            | "ApproveGoal"
            | "DeclineGoal"
            | "SetGoal"
            | "MakeGoalStanding"
            | "ChangeGoal"
            | "ChangeGoalGates"
            | "DropGoal"
            | "ConfirmGoal"
            | "NotYetGoal"
            | "BlockGoal"
            | "AckGoal"
            | "AnswerGoal"
            | "OfferGoal"
            | "AcceptGoal"
            | "ReopenGoal"
    )
}

async fn refused_person_writes(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    request: &str,
    ledger: &mut Ledger,
) -> Result<()> {
    for &(operation, method, suffix) in PERSON_WRITES {
        if !checked_person_operation(operation) {
            continue;
        }
        refused_http(
            server,
            &target.owner.browser,
            Method::from_bytes(method.as_bytes())?,
            &target.path(&format!("{SPACE}{suffix}"))?,
            person_body(operation, fixture, target),
        )
        .await?;
        ledger.insert(format!("case held_{operation}"));
    }
    for (op, suffix, body) in [
        ("ApproveRequest", "approve", json!({})),
        (
            "HandOffRequest",
            "hand-off",
            json!({"to": target.person_id, "reason": "Someone else"}),
        ),
        (
            "ReassignRequest",
            "reassign",
            json!({"to": target.person_id, "reason": "Someone else"}),
        ),
    ] {
        refused_http(
            server,
            &fixture.bob.browser,
            Method::POST,
            &format!("{request}/{suffix}"),
            body,
        )
        .await?;
        ledger.insert(format!("case held_{op}"));
    }
    refused_http(
        server,
        &target.owner.browser,
        Method::DELETE,
        &target.path(&format!("{SPACE}/members/{{member}}"))?,
        json!({"confirm":true}),
    )
    .await
}

async fn refused_http(
    server: &RunningServer,
    token: &crate::TokenHandle,
    method: Method,
    path: &str,
    body: Value,
) -> Result<()> {
    let response = server
        .request(method.clone(), path, Some(token))
        .json(&body)
        .send()
        .await?;
    assert_hold_refusal(response)
        .await
        .with_context(|| format!("{method} {path}"))
}

async fn assert_hold_refusal(response: Response) -> Result<()> {
    let refusal = problem(response, StatusCode::CONFLICT, "space.held").await?;
    ensure!(
        refusal["detail"] == SENTENCE
            && refusal["reason"] == REASON
            // Internal-only routes leave the exit code out.
            && (refusal["exit_code"] == 1 || refusal["exit_code"].is_null()),
        "{refusal}"
    );
    Ok(())
}

const HELD_TOOLS: &[(&str, &str)] = &[
    ("join_space", "JoinSpace"),
    ("withdraw_suggestion", "WithdrawSuggestion"),
    ("read_back_suggestion", "ReadBackSuggestion"),
    ("correct_suggestion", "CorrectSuggestion"),
    ("suggest_goal", "SuggestGoal"),
    ("address_suggestion", "AddressSuggestion"),
    ("decline_suggestion", "DeclineSuggestion"),
    ("change_task", "ChangeTask"),
    ("add_finding", "AddFinding"),
    ("add_round", "AddRound"),
    ("add_spend_report", "AddSpendReport"),
    ("add_goal_update", "AddGoalUpdate"),
    ("revise_plan", "RevisePlan"),
    ("approve_goal", "ApproveGoal"),
    ("decline_goal", "DeclineGoal"),
    ("propose_goal", "ProposeGoal"),
    ("propose_goal_change", "ProposeGoalChange"),
    ("confirm_goal", "ConfirmGoal"),
    ("join_goal", "JoinGoal"),
    ("not_yet_goal", "NotYetGoal"),
    ("block_goal", "BlockGoal"),
    ("ack_goal", "AckGoal"),
    ("answer_goal", "AnswerGoal"),
    ("offer_goal", "OfferGoal"),
    ("accept_goal", "AcceptGoal"),
    ("pursue_goal", "PursueGoal"),
    ("release_goal", "ReleaseGoal"),
    ("bind_goal", "BindGoal"),
    ("decline_knowledge", "RejectPersonRequest"),
    ("not_me_request", "NotMeRequest"),
    ("not_me_task", "NotMeTask"),
    ("answer_request", "AnswerRequest"),
    ("decline_request", "DeclineRequest"),
    ("not_me_knowledge", "NotMeKnowledge"),
    ("up_to_date_knowledge", "UpToDateKnowledge"),
    ("set_personal_context", "SetPersonalContext"),
];

async fn refused_mcp(
    server: &RunningServer,
    target: &Target,
    (joiner, own): (&crate::TokenHandle, &Value),
    ledger: &mut Ledger,
) -> Result<()> {
    for &(name, operation) in HELD_TOOLS {
        let (token, args) = if name == "join_space" {
            (
                joiner,
                json!({"name":"Review helper","code":target.join_code}),
            )
        } else {
            let mut args = arguments(name, target);
            if matches!(name, "answer_request" | "decline_request") {
                args["request_id"] = own["id"].clone();
            }
            (&target.agent, args)
        };
        let result = rpc(
            server,
            &target.namespace,
            token,
            "tools/call",
            json!({"name": name, "arguments": args}),
        )
        .await?;
        let refusal = &result["structuredContent"];
        ensure!(
            result["isError"] == true
                && refusal["code"] == "space.held"
                && refusal["detail"] == SENTENCE
                && refusal["reason"] == REASON,
            "{name}: {result}"
        );
        ledger.insert(format!("case held_{operation}"));
    }
    Ok(())
}

#[doc(hidden)]
#[macro_export]
macro_rules! __fixture_space_hold {
    ($catalog:path) => {
        async fn set_fixture_hold(
            url: String,
            tenant: &str,
            space: Option<::uuid::Uuid>,
            hold: Option<&str>,
        ) -> ::anyhow::Result<()> {
            use ::futures_util::future::BoxFuture;
            use ::lorebay_core::{
                CallerResolver, DatabaseTransactions, LibraryInterfaces, LibrarySettings,
                LibraryState, SpaceHoldInput, SpaceHoldScope, WriteRecord,
            };
            use ::lorebay_database::{Database, DatabaseOptions, begin_read};
            use ::sea_orm::DatabaseTransaction;
            use ::std::sync::Arc;
            use $catalog as hold_messages;
            struct FixtureDatabase(Database);
            impl DatabaseTransactions for FixtureDatabase {
                fn begin_read(&self) -> BoxFuture<'_, ::anyhow::Result<DatabaseTransaction>> {
                    Box::pin(async { Ok(begin_read(self.0.connection()).await?) })
                }
                fn end_read(&self, tx: DatabaseTransaction) -> BoxFuture<'_, ::anyhow::Result<()>> {
                    Box::pin(async move { Ok(tx.commit().await?) })
                }
                fn begin_write(&self) -> BoxFuture<'_, ::anyhow::Result<DatabaseTransaction>> {
                    Box::pin(async { Ok(self.0.begin_write().await?) })
                }
                fn commit_write<'a>(
                    &'a self,
                    tx: DatabaseTransaction,
                    _records: &'a [WriteRecord<'a>],
                ) -> BoxFuture<'a, ::anyhow::Result<()>> {
                    Box::pin(async move { Ok(self.0.commit_write(tx).await?) })
                }
                fn abandon_write(
                    &self,
                    tx: DatabaseTransaction,
                ) -> BoxFuture<'_, ::anyhow::Result<()>> {
                    Box::pin(async move { Ok(tx.rollback().await?) })
                }
            }
            struct NoCaller;
            impl CallerResolver for NoCaller {
                fn resolve<'a>(
                    &'a self,
                    _: &'a ::axum::http::HeaderMap,
                    _: &'a ::axum::http::Extensions,
                ) -> BoxFuture<'a, ::anyhow::Result<Option<::lorebay_core::Caller>>> {
                    Box::pin(async { Ok(None) })
                }
            }
            let database: Arc<dyn DatabaseTransactions> = Arc::new(FixtureDatabase(
                Database::connect(&DatabaseOptions::from_url(url.into())?).await?,
            ));
            let caller: Arc<dyn CallerResolver> = Arc::new(NoCaller);
            let settings = LibrarySettings::builder()
                .catalogs(Arc::new(::lorebay_messages::Catalogs::new(&[
                    &hold_messages::MESSAGES,
                ])))
                .public_url("")
                .web_base("")
                .mcp_path("")
                .server_name("")
                .server_version("")
                .authorization_server("")
                .build();
            let state = LibraryState::new(
                settings,
                LibraryInterfaces::builder()
                    .database(database)
                    .caller(caller)
                    .build(),
            )?;
            ::lorebay_core::change_space_hold(
                &state,
                tenant,
                space.map_or(SpaceHoldScope::Tenant, SpaceHoldScope::Space),
                hold.map(|reason| {
                    SpaceHoldInput::builder()
                        .reason(reason)
                        .sentence(::lorebay_messages::message!(
                            hold_messages,
                            "review-required"
                        ))
                        .build()
                }),
            )
            .await?;
            Ok(())
        }
    };
}
