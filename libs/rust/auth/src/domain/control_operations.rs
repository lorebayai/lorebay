use std::slice::from_ref;
use std::sync::Arc;

use anyhow::Context;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_core::{
    AgentMembershipError, ApprovalValue, CallTarget, Caller, CallerError, ChangeReading,
    ControlOperation, ControlRequest, PersonRequestEntry, PersonRequestError, ReadingLine, Refusal,
    RefusalKind, ResolveAsk, ResolvedAsk, ServerWordsInput, StoredReason, TextSanitizer, Verdict,
    Write, WriteOperation, agent_departure_approval_values, agent_departure_reading, change_holds,
    lock_agent_control_departure, qualified_agent_name,
};
use lorebay_messages::message;
use lorebay_types::{Clock, Parts, unix_millis};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{AccessError, AgentTenantLock, lock_sponsored_control_links};
use super::account_deletion::refuse_deleted_account;
use super::agents::{AgentError, resolve_agent_target, resolve_sponsor_target};
use super::named_agents::{
    ControlMode, ControlTarget, NamedAgentError, carried_agents, control_agent, control_connection,
    disconnection_reason, protect_last_connection,
};
use super::stored::{require_stored_id, stored_id, wire_time};
use crate::entity::{agent, agent_sign_in};
use crate::problem::{agent_only, sponsor_only_disconnect_generic};
use crate::repository::{agent::AgentRepository, agent_sign_in::AgentSignInRepository};
use crate::{AgentSignInTimers, messages};

/// The agent operations auth owns, assembled before the library is opened.
pub fn agent_control_operations(parts: &Parts) -> anyhow::Result<Vec<Arc<dyn ControlOperation>>> {
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let timers = parts
        .get::<AgentSignInTimers>()
        .context("missing AgentSignInTimers")?;
    Ok([ControlKind::Agent, ControlKind::SignIn]
        .into_iter()
        .map(|kind| {
            Arc::new(AgentOperation {
                clock: clock.clone(),
                timers: timers.clone(),
                kind,
            }) as Arc<dyn ControlOperation>
        })
        .collect())
}

#[derive(Clone, Copy)]
enum ControlKind {
    Agent,
    SignIn,
}

struct AgentOperation {
    clock: Arc<dyn Clock>,
    timers: AgentSignInTimers,
    kind: ControlKind,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedAgent {
    agent: String,
    sponsor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedSignIn {
    sign_in: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredTarget {
    #[serde(alias = "agent_id", alias = "sign_in_id")]
    id: Uuid,
    person_id: Uuid,
    account_id: Uuid,
    sponsor: Option<Uuid>,
}

impl ControlOperation for AgentOperation {
    fn name(&self) -> &'static str {
        match self.kind {
            ControlKind::Agent => "disconnect_agent",
            ControlKind::SignIn => "disconnect_sign_in",
        }
    }
    fn operation(&self) -> WriteOperation {
        match self.kind {
            ControlKind::Agent => WriteOperation::DisconnectAgent,
            ControlKind::SignIn => WriteOperation::DisconnectSignIn,
        }
    }
    fn in_space(&self) -> bool {
        false
    }

    fn asks(
        &self,
        _place: &str,
        target: Option<&PersonRequestEntry>,
        _arguments: &Value,
    ) -> String {
        let fallback = match self.kind {
            ControlKind::Agent => "the agent",
            ControlKind::SignIn => "the sign-in",
        };
        let title = target.map_or(fallback, |target| target.title.as_str());
        format!("disconnecting {title}")
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        _space: Option<&'a str>,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            let sponsored = arguments
                .get("sponsor")
                .is_some_and(|value| !value.is_null());
            if sponsored
                && !write
                    .state()
                    .permissions(write.transaction(), approver)
                    .await?
                    .iter()
                    .any(|permission| permission == "manage_agents")
            {
                let settings = write.state().settings();
                let input = ServerWordsInput::builder()
                    .agent("the agent")
                    .sponsor("their person")
                    .tenant("this organization")
                    .action("disconnect")
                    .build();
                let sentence = sponsor_only_disconnect_generic(&settings.server_words, &input);
                return Err(CallerError::Refused(
                    Refusal::builder()
                        .kind(RefusalKind::Rule)
                        .code("access.role_not_allowed")
                        .sentence(sentence)
                        .build(),
                )
                .into());
            }
            Ok(CallTarget::None)
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let target = self.resolve_target(write, &ask).await?;
            let mut arguments = serde_json::to_value(&target).map_err(anyhow::Error::from)?;
            if let Some(fields) = arguments.as_object_mut() {
                fields.remove("id");
                fields.insert(
                    match self.kind {
                        ControlKind::Agent => "agent_id",
                        ControlKind::SignIn => "sign_in_id",
                    }
                    .into(),
                    serde_json::json!(target.id),
                );
            }
            let request = ControlRequest::builder()
                .id(Uuid::nil())
                .tenant_id(require_stored_id(&ask.approver.tenant_id)?)
                .space_id(None)
                .waits_on(Some(require_stored_id(&ask.approver.person_id)?))
                .arguments(Some(arguments.clone()))
                .build();
            match self.check(write.transaction(), &request).await? {
                Verdict::Refused(error) => return Err(error),
                Verdict::Gone { .. } => return Err(not_found()),
                Verdict::AlreadyHolds(_) | Verdict::Ready(_) => {}
            }
            let entry = self
                .target(write.transaction(), Some(ask.approver), &request)
                .await?
                .ok_or_else(not_found)?;
            let mut values = vec![
                ApprovalValue::builder()
                    .name(message!(messages, "control-approval-label-target").english())
                    .value(entry.title.clone())
                    .build(),
            ];
            if matches!(self.kind, ControlKind::Agent) {
                let departure = self.departure(write, ask.approver, target.id).await?;
                values.extend(
                    agent_departure_approval_values(write, ask.approver, &departure)
                        .await
                        .map_err(membership_error)?,
                );
            }
            Ok(ResolvedAsk::builder()
                .arguments(arguments)
                .prompt(format!("Disconnect {}", entry.title))
                .values(values)
                .concerns_person(true)
                .subject(None)
                .removed(TextSanitizer::new())
                .build())
        }
        .boxed()
    }

    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        viewer: &'a Caller,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        async move {
            let target = self.target(write.transaction(), Some(viewer), request);
            let Some(entry) = target.await? else {
                return Ok(None);
            };
            let action = format!("Disconnect {}", entry.title);
            let label = message!(messages, "control-approval-label-target").english();
            let mut lines = vec![ReadingLine::stated(label, entry.title)];
            if matches!(self.kind, ControlKind::Agent) {
                let departure = self
                    .departure(write, viewer, stored::<StoredTarget>(request)?.id)
                    .await?;
                let approval = Some(request.id);
                let effects = agent_departure_reading(write, viewer, &departure, approval).await;
                lines.extend(effects.map_err(membership_error)?);
            }
            Ok(Some(
                ChangeReading::builder().action(action).lines(lines).build(),
            ))
        }
        .boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let target: StoredTarget = stored(request)?;
            let actor = (
                require_stored_id(caller.account_id.as_deref().ok_or_else(not_found)?)?,
                require_stored_id(&caller.person_id)?,
            );
            lock_sponsored_control_links(
                write.transaction(),
                request.tenant_id,
                actor,
                (target.account_id, target.person_id),
                AgentTenantLock::PersonChange,
            )
            .await
            .map_err(|error| named_error(error.into()))?;
            AgentSignInRepository::builder()
                .connection(write.transaction())
                .build()
                .lock_live_in_tenant_for_update(request.tenant_id, target.account_id)
                .await?;
            if matches!(self.kind, ControlKind::Agent) {
                lock_agent_control_departure(
                    write,
                    &request.tenant_id.to_string(),
                    (target.person_id, target.id),
                    (None, request.id),
                )
                .await?;
            }
            Ok(())
        }
        .boxed()
    }

    fn target<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        reader: Option<&'a Caller>,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<PersonRequestEntry>, PersonRequestError>> {
        async move {
            let target: StoredTarget = stored(request)?;
            let (kind, title) = match self.kind {
                ControlKind::Agent => {
                    let Some(agent) = read_agent(tx, request.tenant_id, target.id).await? else {
                        return Ok(None);
                    };
                    let person = lorebay_core::person_by_id(
                        tx,
                        &request.tenant_id.to_string(),
                        &target.person_id.to_string(),
                    )
                    .await
                    .map_err(|error| named_error(error.into()))?;
                    let show_sponsor = reader
                        .is_none_or(|reader| reader.person_id != target.person_id.to_string());
                    let sponsor = show_sponsor
                        .then_some(person.as_ref())
                        .flatten()
                        .map(|person| person.name.as_str());
                    ("agent", qualified_agent_name(&agent.name, sponsor))
                }
                ControlKind::SignIn => {
                    let Some(sign_in) = read_sign_in(tx, request.tenant_id, target.id).await?
                    else {
                        return Ok(None);
                    };
                    ("sign_in", sign_in.tool_name)
                }
            };
            Ok(Some(PersonRequestEntry {
                kind: kind.into(),
                id: target.id.to_string(),
                key: None,
                short_link: None,
                path: String::new(),
                title,
                title_code: None,
                title_values: None,
                version: Some(1),
            }))
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let target: StoredTarget = stored(request)?;
            match self.kind {
                ControlKind::Agent => {
                    let Some(agent) = read_agent(tx, request.tenant_id, target.id).await? else {
                        return Ok(gone());
                    };
                    if agent.disconnected_at.is_some() {
                        return Ok(Verdict::AlreadyHolds(change_holds("agent", "", "", "")));
                    }
                    match refuse_deleted_account(tx, target.account_id).await {
                        Ok(()) => {}
                        Err(AccessError::AccountDeleted) => return Ok(gone()),
                        Err(error) => return Err(named_error(error.into())),
                    }
                }
                ControlKind::SignIn => {
                    let Some(row) = read_sign_in(tx, request.tenant_id, target.id).await? else {
                        return Ok(gone());
                    };
                    let cutoff = self.timers.retention_cutoff(self.clock.as_ref())?;
                    if row.ended_at.is_some_and(|at| wire_time(at) < cutoff) {
                        return Ok(gone());
                    }
                    if row.ended_at.is_some() {
                        return Ok(Verdict::AlreadyHolds(change_holds("sign-in", "", "", "")));
                    }
                    let rows = AgentSignInRepository::builder()
                        .connection(tx)
                        .build()
                        .live_for_person(
                            request.tenant_id,
                            target.person_id,
                            unix_millis(self.clock.now()).map_err(anyhow::Error::from)?,
                        )
                        .await?;
                    let agents = carried_agents(tx, request.tenant_id, row.id)
                        .await
                        .map_err(named_error)?;
                    if let Err(error) = protect_last_connection(
                        tx,
                        &row,
                        &agents,
                        &rows,
                        unix_millis(self.clock.now()).map_err(anyhow::Error::from)?,
                    )
                    .await
                    {
                        return Ok(Verdict::Refused(named_error(error)));
                    }
                }
            }
            Ok(Verdict::Ready(None))
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let target: StoredTarget = stored(request)?;
            let rows = AgentSignInRepository::builder()
                .connection(write.transaction())
                .build()
                .lock_live_in_tenant_for_update(request.tenant_id, target.account_id)
                .await?;
            let id = target.id.to_string();
            let account = target.account_id.to_string();
            let sponsor = target.person_id.to_string();
            let control = ControlTarget::builder()
                .id(id.as_str())
                .account(account.as_str())
                .sponsor(sponsor.as_str())
                .mode(ControlMode::Confirm)
                .now(unix_millis(self.clock.now()).map_err(anyhow::Error::from)?)
                .build();
            let reason_limit = write.state().settings().core.texts.reason;
            match self.kind {
                ControlKind::Agent => {
                    control_agent(write, approver, &rows, control, reason_limit).await
                }
                ControlKind::SignIn => {
                    control_connection(
                        (&self.timers, self.clock.as_ref()),
                        write,
                        approver,
                        &rows,
                        control,
                    )
                    .await
                }
            }
            .map_err(named_error)?;
            Ok(())
        }
        .boxed()
    }
}

impl AgentOperation {
    async fn resolve_target(
        &self,
        write: &Write<'_>,
        ask: &ResolveAsk<'_>,
    ) -> Result<StoredTarget, PersonRequestError> {
        let tenant = require_stored_id(&ask.approver.tenant_id)?;
        let person = require_stored_id(&ask.approver.person_id)?;
        match self.kind {
            ControlKind::Agent => {
                let input: AskedAgent =
                    serde_json::from_value(Value::Object(ask.arguments.clone()))
                        .map_err(invalid_arguments)?;
                let sponsor = match input.sponsor.as_deref() {
                    Some(sponsor) => Some(
                        resolve_sponsor_target(
                            write.transaction(),
                            &ask.approver.tenant_id,
                            sponsor,
                        )
                        .await
                        .map_err(agent_error)?,
                    ),
                    None => None,
                };
                let row = resolve_agent_target(
                    write.transaction(),
                    (tenant, person),
                    (&input.agent, sponsor),
                    false,
                )
                .await
                .map_err(agent_error)?;
                Ok(StoredTarget {
                    id: row.id,
                    person_id: row.sponsor_person_id,
                    account_id: row.account_id,
                    sponsor,
                })
            }
            ControlKind::SignIn => {
                let input: AskedSignIn =
                    serde_json::from_value(Value::Object(ask.arguments.clone()))
                        .map_err(invalid_arguments)?;
                let id = stored_id(&input.sign_in).ok_or_else(not_found)?;
                let row = read_sign_in(write.transaction(), tenant, id)
                    .await?
                    .filter(|row| row.sponsor_person_id == person)
                    .ok_or_else(not_found)?;
                Ok(StoredTarget {
                    id,
                    person_id: person,
                    account_id: row.account_id,
                    sponsor: None,
                })
            }
        }
    }

    async fn departure(
        &self,
        write: &Write<'_>,
        caller: &Caller,
        agent: Uuid,
    ) -> Result<lorebay_core::AgentDepartureInput, PersonRequestError> {
        Ok(lorebay_core::AgentDepartureInput::builder()
            .agent_id(agent.to_string())
            .space_id(None)
            .cause("agent_disconnected")
            .reason(
                disconnection_reason(
                    write.transaction(),
                    caller,
                    write.state().settings().core.texts.reason,
                )
                .await
                .map_err(named_error)?,
            )
            .membership(lorebay_core::AgentMembershipEffect::Remove)
            .actor_id(Some(caller.person_id.clone()))
            .now(unix_millis(self.clock.now()).map_err(anyhow::Error::from)?)
            .build())
    }
}

async fn read_agent(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    id: Uuid,
) -> Result<Option<agent::Model>, PersonRequestError> {
    Ok(AgentRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant, from_ref(&id))
        .await?
        .into_iter()
        .next())
}

async fn read_sign_in(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    id: Uuid,
) -> Result<Option<agent_sign_in::Model>, PersonRequestError> {
    Ok(AgentSignInRepository::builder()
        .connection(tx)
        .build()
        .read_by_id(id)
        .await?
        .filter(|row| row.tenant_id == tenant))
}

pub(super) fn stored<T: DeserializeOwned>(
    request: &ControlRequest,
) -> Result<T, PersonRequestError> {
    serde_json::from_value(request.arguments.clone().unwrap_or_default())
        .map_err(|error| anyhow::Error::from(error).into())
}

pub(super) fn gone() -> Verdict {
    Verdict::Gone {
        cause: "not_found.generic",
        words: StoredReason::Coded {
            code: "work_end.control_target_gone".into(),
            values: Map::new(),
        },
    }
}
fn not_found() -> PersonRequestError {
    PersonRequestError::NotFound
}
fn named_error(error: NamedAgentError) -> PersonRequestError {
    match error {
        NamedAgentError::NotFound => PersonRequestError::NotFound,
        NamedAgentError::Caller(error) => error.into(),
        NamedAgentError::Space(error) => error.into(),
        NamedAgentError::Database(error) => error.into(),
        NamedAgentError::Internal(error) => error.into(),
        other => CallerError::Refused(
            Refusal::builder()
                .kind(RefusalKind::Conflict)
                .code(if matches!(other, NamedAgentError::OnlyOne) {
                    "agent_sign_in.only_one"
                } else {
                    "not_found.generic"
                })
                .sentence(other.message())
                .build(),
        )
        .into(),
    }
}

pub(super) fn invalid_arguments(error: serde_json::Error) -> PersonRequestError {
    PersonRequestError::Validation {
        field: "arguments",
        detail: agent_only(error.to_string()),
    }
}

fn membership_error(error: AgentMembershipError) -> PersonRequestError {
    match error {
        AgentMembershipError::Caller(error) => error.into(),
        AgentMembershipError::Space(error) => error.into(),
        AgentMembershipError::Database(error) => error.into(),
        AgentMembershipError::Internal(error) => error.into(),
        other => CallerError::Refused(
            Refusal::builder()
                .kind(RefusalKind::Rule)
                .code("not_found.generic")
                .sentence(other.message())
                .build(),
        )
        .into(),
    }
}

fn agent_error(error: AgentError) -> PersonRequestError {
    match error {
        AgentError::NotFound => PersonRequestError::NotFound,
        AgentError::LibraryCaller(error) => error.into(),
        AgentError::InvalidInput { field, detail, .. }
        | AgentError::InvalidFilter { field, detail } => {
            PersonRequestError::Validation { field, detail }
        }
        AgentError::Database(error) => error.into(),
        AgentError::Internal(error) => error.into(),
        AgentError::Tenant(error) => named_error(error.into()),
        other => anyhow::Error::from(other).into(),
    }
}
