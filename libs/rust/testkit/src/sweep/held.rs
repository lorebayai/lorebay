use anyhow::{Context, Result, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{AuthKind, RunningServer, TwoTenants};

use super::archived::{
    PERSON_WRITES, pending_agent, person_body, private_writes, save_context, state_change,
};
use super::mcp::{arguments, rpc, tool};
use super::routes::{Target, problem, read};
use super::{Ledger, text};

const SPACE: &str = "/v1/namespaces/{namespace}/spaces/{space}";
const REASON: &str = "review_required";
const SENTENCE: &str = "This space is read-only while the review is open.";

pub(super) async fn run(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    tenant_wide: bool,
    ledger: &mut Ledger,
) -> Result<()> {
    let path = target.path(SPACE)?;
    let pc = format!("{path}/personal-context");
    let saved = save_context(server, target, &pc).await?;
    let proposal = tool(
        server, &target.namespace, &target.agent, "propose_personal_context",
        json!({"space_id":target.space["id"], "revision":saved["revision"], "text":"Prefer examples"}),
    ).await?;
    let pending = pending_agent(server, target, &path, text(&target.space, "name")?).await?;
    let bob = add_waiter(server, fixture, target, &path).await?;
    let (approval, question) = request_decisions(server, target, &bob).await?;
    let space = Uuid::parse_str(text(&target.space, "id")?)?;
    let scope = (!tenant_wide).then_some(space);
    let joiner = server
        .host
        .mint_token(&target.owner, &target.namespace, AuthKind::AgentSignIn)
        .await?;
    server
        .host
        .set_space_hold(&target.namespace.id, scope, Some((REASON, SENTENCE)))
        .await?;
    assert_held_reads(server, target, &path, ledger).await?;
    let before = target.space_snapshot(server).await?;
    refused_person_writes(server, fixture, target, scope, ledger).await?;
    refused_mcp(server, target, &joiner, scope, ledger).await?;
    refused_decisions(
        (server, target),
        fixture,
        &path,
        (&approval, &question, &pending),
        ledger,
    )
    .await?;
    ensure!(
        target.space_snapshot(server).await? == before,
        "held calls changed the space"
    );
    ensure!(read(server, &pc, &target.owner.browser).await?["revision"] == proposal["revision"]);
    private_writes(server, target, None, &proposal, ledger).await?;
    finish_held_space(server, fixture, target, (&approval, &bob, scope), ledger).await
}

async fn request_decisions(
    server: &RunningServer,
    target: &Target,
    bob: &str,
) -> Result<(Value, Value)> {
    let approval = tool(
        server,
        &target.namespace,
        &target.agent,
        "ask_approval",
        json!({"space_id":target.space["id"], "to":bob, "action":"Continue this work?"}),
    )
    .await?;
    let question = tool(
        server, &target.namespace, &target.agent, "ask_question",
        json!({"space_id":target.space["id"], "to":bob, "question":"Where next?", "options":[{"label":"North"}]}),
    ).await?;
    Ok((approval, question))
}

async fn assert_held_reads(
    server: &RunningServer,
    target: &Target,
    path: &str,
    ledger: &mut Ledger,
) -> Result<()> {
    let session = tool(
        server,
        &target.namespace,
        &target.agent,
        "get_session_start",
        json!({"space_id":target.space["id"], "agent_id":target.agent_id, "session_id":"hold-review"}),
    )
    .await?;
    ensure!(session["space"]["hold"]["sentence"] == SENTENCE);
    ledger.insert("case held_BindAgentSession".into());
    ledger.insert("case held_RecordSpaceContextDelivery".into());
    let join_prompt = format!("{path}/join-prompt?tool=other");
    ensure!(
        read(server, &join_prompt, &target.owner.browser).await?["join_code"] == target.join_code
    );
    Ok(())
}

async fn refused_decisions(
    (server, target): (&RunningServer, &Target),
    fixture: &TwoTenants,
    path: &str,
    (approval, question, pending): (&Value, &Value, &Value),
    ledger: &mut Ledger,
) -> Result<()> {
    for (request, action, operation, body) in [
        (approval, "approve", "ApproveRequest", json!({})),
        (approval, "decline", "DeclineRequest", json!({})),
        (
            question,
            "answer",
            "AnswerRequest",
            json!({"option":question["words"]["options"][0]["id"]}),
        ),
    ] {
        refused_http(
            server,
            &fixture.bob.browser,
            Method::POST,
            &format!("{path}/requests/{}/{action}", text(request, "id")?),
            body,
        )
        .await?;
        ledger.insert(format!("case held_{operation}"));
    }
    let agent = text(&pending["agent"], "id")?;
    for (operation, action) in [("OkAgent", "ok"), ("DeclineAgent", "decline")] {
        let path = target.path(&format!(
            "/v1/namespaces/{{namespace}}/agents/{agent}/{action}"
        ))?;
        refused_http(
            server,
            &target.owner.browser,
            Method::POST,
            &path,
            json!({"space": target.space["id"]}),
        )
        .await?;
        ledger.insert(format!("case held_{operation}"));
    }
    Ok(())
}

async fn finish_held_space(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    (approval, bob, scope): (&Value, &str, Option<Uuid>),
    ledger: &mut Ledger,
) -> Result<()> {
    let path = target.path(SPACE)?;
    let remove = format!("{path}/members/{}", fixture.bob.username);
    server
        .request(Method::DELETE, &remove, Some(&target.owner.browser))
        .json(&json!({"confirm":true}))
        .send()
        .await?
        .error_for_status()?;
    let request = read(
        server,
        &format!("{path}/requests/{}", text(approval, "id")?),
        &target.owner.browser,
    )
    .await?;
    ensure!(
        request["waits_on"]["id"] != bob,
        "removal left its request waiting on the removed person"
    );
    ledger.insert("case held_RemoveMember".into());
    state_change(server, target, "archive", "archived").await?;
    ledger.insert("case held_ArchiveSpace".into());
    refused_http(
        server,
        &target.owner.browser,
        Method::POST,
        &format!("{path}/restore"),
        json!({}),
    )
    .await?;
    ledger.insert("case held_RestoreSpace".into());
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

async fn refused_person_writes(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    scope: Option<Uuid>,
    ledger: &mut Ledger,
) -> Result<()> {
    for &(operation, method, suffix) in PERSON_WRITES {
        if operation == "RemoveMember"
            || (scope.is_none() && !matches!(operation, "ChangeSpace" | "RotateJoinCode"))
        {
            continue;
        }
        let path =
            target.path(&format!("{SPACE}{suffix}").replace("{member}", &fixture.bob.username))?;
        refused_http(
            server,
            &target.owner.browser,
            Method::from_bytes(method.as_bytes())?,
            &path,
            person_body(operation, fixture, target),
        )
        .await?;
        ledger.insert(format!("case held_{operation}"));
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
    let refusal = problem(response, StatusCode::CONFLICT, "space.held")
        .await
        .with_context(|| format!("{method} {path}"))?;
    ensure!(
        refusal["detail"] == SENTENCE && refusal["reason"] == REASON && refusal["exit_code"] == 1,
        "{refusal}"
    );
    Ok(())
}

async fn refused_mcp(
    server: &RunningServer,
    target: &Target,
    joiner: &crate::TokenHandle,
    scope: Option<Uuid>,
    ledger: &mut Ledger,
) -> Result<()> {
    for (name, operation) in [
        ("join_space", "JoinSpace"),
        ("change_task", "ChangeTask"),
        ("set_personal_context", "SetPersonalContext"),
        ("add_checkpoint", "AddCheckpoint"),
        ("ask_approval", "AskApproval"),
        ("ask_question", "AskQuestion"),
        ("cancel_task", "CancelTask"),
        ("claim_task", "ClaimTask"),
        ("create_task", "CreateTask"),
        ("finish_task", "FinishTask"),
        ("link_file", "LinkFile"),
        ("propose_knowledge", "SubmitPersonRequest"),
        ("propose_personal_context", "ProposePersonalContext"),
        ("revise_request", "RevisePersonRequest"),
        ("start_task", "StartTask"),
        ("upload_file", "RegisterAgentFile"),
        ("withdraw_request", "WithdrawRequest"),
    ] {
        if scope.is_none() && !matches!(name, "join_space" | "change_task" | "set_personal_context")
        {
            continue;
        }
        let (token, args) = if name == "join_space" {
            (
                joiner,
                json!({"name":"Review helper","code":target.join_code}),
            )
        } else {
            (&target.agent, arguments(name, target))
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
    () => {
        async fn set_fixture_hold(
            url: String,
            tenant: &str,
            space: Option<::uuid::Uuid>,
            hold: Option<(&str, &str)>,
        ) -> ::anyhow::Result<()> {
            use ::futures_util::future::BoxFuture;
            use ::lorebay_core::{
                CallerResolver, DatabaseTransactions, LibraryInterfaces, LibrarySettings,
                LibraryState, SpaceHoldInput, SpaceHoldScope, WriteRecord,
            };
            use ::lorebay_database::{Database, DatabaseOptions, begin_read};
            use ::sea_orm::DatabaseTransaction;
            use ::std::sync::Arc;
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
                hold.map(|(reason, sentence)| {
                    SpaceHoldInput::builder()
                        .reason(reason)
                        .sentence(sentence)
                        .build()
                }),
            )
            .await?;
            Ok(())
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __held_write_cases {
    () => {
        $crate::__held_write_cases! {
            checked [
                AddCheckpoint, AddComment, AddMember, AnswerRequest, ApprovePersonRequest,
                ApprovePersonalContextProposal, ApproveRequest, ArchiveSpace, AskApproval,
                AskQuestion, BindAgentSession, CancelTask, ChangeKnowledgeEntry, ChangeMember,
                ChangeSpace, ChangeTask, ClaimTask, CreateKnowledgeEntry, CreateTask, DeclineAgent,
                DeclinePersonalContextProposal, DeclineRequest, DeleteComment,
                DeleteKnowledgeEntry, DeletePersonalContext, EditComment, FinishTask, JoinSpace,
                LinkFile, OkAgent, ProposePersonalContext, RecordSpaceContextDelivery,
                RegisterAgentFile, RejectPersonRequest, RemoveAgent, RemoveMember, RestoreSpace,
                RevisePersonRequest, RollBackKnowledgeEntry, RotateJoinCode, RuleKnowledge,
                SetPersonalContext, StartTask, SubmitPersonRequest, WithdrawRequest,
            ];
            remaining [
                AcceptTask, AddExportContents, AddPerson, AddRequestReminders, ChangeLapsedClaims,
                ChangeNotificationSettings, ChangePerson, ChangePersonGrants, ChangeProfile,
                ChangeQuietFlags, ChangeSpaceHold, ChangeSpaceRoleCap, ChangeTenant,
                CompleteAgentFile, CreateAccount, CreateAgentSignIn, CreateCliSignIn,
                CreateConfirmLink, CreateExport, CreateSession, CreateSetupLink, CreateSpace,
                CreateTenant, DeclineTask, DeleteAccount, DeleteAgentFile,
                DeleteExpiredAuthorizationCodes, DeleteExpiredConsentHandOffs,
                DeleteExpiredDeviceSignInRequests, DeleteExpiredSignIns, DeleteReadyExports,
                DeleteReplacedRefreshTokens, DeleteSession, DeleteTask, DeleteTenant,
                DeleteUnusedClients, DisconnectAgent, DisconnectSignIn, EndAbandonedStores,
                JoinSpaceAsOwner, MarkInboxRead, MarkUnusedAgentSignIn, PassPersonRequest,
                RecordRequestPickup, RefuseAgentFile, RemovePerson, ReturnTask, ReviewTask,
                VerifyTask, WithdrawPersonRequest,
            ];
        }
    };
    (checked [$($checked:ident),+ $(,)?]; remaining [$($remaining:ident),+ $(,)?];) => {
        fn held_write_results(ledger: &$crate::IsolationLedger) -> ::anyhow::Result<()> {
            use ::lorebay_core::WriteOperation;
            fn case(operation: WriteOperation) -> Option<&'static str> {
                match operation {
                    $(WriteOperation::$checked => Some(stringify!($checked)),)+
                    $(WriteOperation::$remaining => None,)+
                }
            }
            $(
                if let Some(name) = case(WriteOperation::$checked) {
                    ::anyhow::ensure!(ledger.contains(&format!("case held_{name}")), "unexecuted hold case: {name}");
                }
            )+
            Ok(())
        }
    };
}
