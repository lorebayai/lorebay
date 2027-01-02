use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_messages::message;
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_departure::{apply_agent_removal, removal_input};
use super::change_reading::{ChangeReading, change_holds};
use super::control_members::find_person;
use super::control_operations::{current_space, lock_request_and_space, parse, row_space};
use super::request_routing::lock_control_caller;
use super::space_access::{READ_ROLES, check_space_membership};
use super::stored::stored_id;
use super::tenants::TenantError;
use crate::entity::member;
use crate::messages;
use crate::repository::MemberRepository;
use crate::{
    AgentMemberTarget, AgentMembershipError, CallTarget, Caller, CallerError, ControlOperation,
    ControlRequest, PersonRequestEntry, PersonRequestError, PersonWordPlace, Refusal, RefusalKind,
    ResolveAsk, ResolvedAsk, ServerWordsInput, SpaceRole, StoredReason, TextSanitizer, Verdict,
    Write, WriteOperation, agent_departure_approval_values, agent_departure_reading,
    find_agent_member, lock_agent_control_departure, qualified_agent_name,
};

pub(super) struct RemoveAgent;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedAgent {
    agent: String,
    sponsor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredAgent {
    agent_id: Uuid,
    person_id: Uuid,
    sponsor: Option<Uuid>,
}

impl ControlOperation for RemoveAgent {
    fn name(&self) -> &'static str {
        "remove_agent"
    }
    fn operation(&self) -> WriteOperation {
        WriteOperation::RemoveAgent
    }

    fn asks(&self, place: &str, target: Option<&PersonRequestEntry>, _arguments: &Value) -> String {
        let name = target.map_or("the agent", |entry| entry.title.as_str());
        format!("removing {name} from {place}")
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: Option<&'a str>,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            let space = space.ok_or(PersonRequestError::NotFound)?;
            let sponsored = arguments
                .get("sponsor")
                .is_some_and(|value| !value.is_null());
            check_space_membership(write.access(), approver, space, READ_ROLES, false).await?;
            if sponsored
                && !write
                    .state()
                    .permissions(write.transaction(), approver)
                    .await?
                    .iter()
                    .any(|permission| permission == "manage_agents")
            {
                let sentence = write
                    .state()
                    .settings()
                    .server_words
                    .render_message(
                        PersonWordPlace::SponsorOnlyAgentControl,
                        &ServerWordsInput::builder()
                            .agent("the agent")
                            .sponsor("their person")
                            .tenant("this organization")
                            .action("remove")
                            .build(),
                        || message!(messages, "core-sponsor-only-agent-control-generic"),
                    )
                    .unwrap_or_default();
                return Err(CallerError::Refused(
                    Refusal::builder()
                        .kind(RefusalKind::Rule)
                        .code("access.role_not_allowed")
                        .sentence(sentence)
                        .build(),
                )
                .into());
            }
            Ok(CallTarget::Space(space))
        }
        .boxed()
    }

    fn target_rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: Option<&'a str>,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let target: StoredAgent =
                serde_json::from_value(arguments.clone()).map_err(anyhow::Error::from)?;
            if target.sponsor.is_none() && target.person_id.to_string() != approver.person_id {
                let found = check_space_membership(
                    write.access(),
                    approver,
                    space.ok_or(PersonRequestError::NotFound)?,
                    READ_ROLES,
                    false,
                )
                .await?;
                if !matches!(found.role, SpaceRole::Owner | SpaceRole::Admin) {
                    return Err(crate::SpaceAccessError::PermissionRequired.into());
                }
            }
            Ok(())
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let input: AskedAgent = parse(ask.arguments.clone())?;
            let sponsor = match input.sponsor.as_deref() {
                Some(sponsor) => {
                    find_person(write.transaction(), &ask.approver.tenant_id, sponsor)
                        .await?
                        .id
                }
                None => Uuid::parse_str(&ask.approver.person_id).map_err(anyhow::Error::from)?,
            };
            let member = find_target(write, &ask, &input, sponsor).await?;
            let stored = StoredAgent {
                agent_id: member.agent_id.ok_or(PersonRequestError::NotFound)?,
                person_id: member.account_id,
                sponsor: input.sponsor.as_ref().map(|_| sponsor),
            };
            let arguments = serde_json::to_value(&stored).map_err(anyhow::Error::from)?;
            let space = ask.space()?.to_string();
            self.target_rights(write, ask.approver, Some(&space), &arguments)
                .await?;
            let departure = removal_input(
                write.transaction(),
                ask.approver,
                &stored.agent_id.to_string(),
                &ask.space()?.to_string(),
                write.state().settings().core.texts.reason,
            )
            .await
            .map_err(agent_error)?;
            let values = agent_departure_approval_values(write, ask.approver, &departure)
                .await
                .map_err(agent_error)?;
            let sponsor_name = if member.account_id.to_string() != ask.approver.person_id {
                crate::person_by_id(
                    write.transaction(),
                    &ask.approver.tenant_id,
                    &member.account_id.to_string(),
                )
                .await
                .map_err(tenant_error)?
                .map(|person| person.name)
            } else {
                None
            };
            let name = qualified_agent_name(
                member.agent_name.as_deref().unwrap_or_default(),
                sponsor_name.as_deref(),
            );
            Ok(ResolvedAsk::builder()
                .arguments(arguments)
                .prompt(format!("Remove {name} from {}", ask.space_name))
                .values(values)
                .concerns_person(true)
                .subject(None)
                .removed(TextSanitizer::new())
                .build())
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
            lock_control_caller(write, caller).await?;
            let stored = stored(request)?;
            let space = row_space(request)?;
            lock_agent_control_departure(
                write,
                &caller.tenant_id,
                (stored.person_id, stored.agent_id),
                (Some(space), request.id),
            )
            .await?;
            lock_request_and_space(write, space, request.id).await?;
            Ok(())
        }
        .boxed()
    }

    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        async move {
            let transaction = write.transaction();
            let Some(target) = self.target(transaction, Some(approver), row).await? else {
                return Ok(None);
            };
            let space = row_space(row)?;
            let name = current_space(transaction, space).await?.0.name;
            let departure = removal_input(
                transaction,
                approver,
                &stored(row)?.agent_id.to_string(),
                &space.to_string(),
                write.state().settings().core.texts.reason,
            )
            .await
            .map_err(agent_error)?;
            let lines = agent_departure_reading(write, approver, &departure, Some(row.id))
                .await
                .map_err(agent_error)?;
            Ok(Some(
                ChangeReading::builder()
                    .action(format!("Remove {} from {name}", target.title))
                    .lines(lines)
                    .build(),
            ))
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
            let stored = stored(request)?;
            let member = MemberRepository::builder()
                .connection(tx)
                .build()
                .by_agent(row_space(request)?, stored.agent_id)
                .await?;
            let Some(member) = member else {
                return Ok(None);
            };
            let person = crate::person_by_id(
                tx,
                &request.tenant_id.to_string(),
                &stored.person_id.to_string(),
            )
            .await
            .map_err(tenant_error)?;
            let sponsor = person
                .as_ref()
                .filter(|_| {
                    reader.is_none_or(|reader| reader.person_id != stored.person_id.to_string())
                })
                .map(|person| person.name.as_str());
            Ok(Some(PersonRequestEntry {
                kind: "agent".into(),
                id: stored.agent_id.to_string(),
                key: None,
                short_link: None,
                path: String::new(),
                title: qualified_agent_name(
                    member.agent_name.as_deref().unwrap_or_default(),
                    sponsor,
                ),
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
            let stored = stored(request)?;
            let member = MemberRepository::builder()
                .connection(tx)
                .build()
                .by_agent(row_space(request)?, stored.agent_id)
                .await?;
            Ok(match member {
                Some(member) if matches!(member.state.as_str(), "active" | "pending") => {
                    Verdict::Ready(None)
                }
                Some(_) => Verdict::AlreadyHolds(change_holds("out", "", "", "")),
                None => Verdict::Gone {
                    cause: "not_found.generic",
                    words: StoredReason::coded(
                        "work_end.agent_gone",
                        message!(messages, "work-end-agent-gone"),
                    ),
                },
            })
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
            let stored = stored(request)?;
            let space = row_space(request)?;
            current_space(write.transaction(), space).await?;
            let member = MemberRepository::builder()
                .connection(write.transaction())
                .build()
                .by_agent(space, stored.agent_id)
                .await?
                .ok_or(PersonRequestError::NotFound)?;
            let departure = removal_input(
                write.transaction(),
                approver,
                &stored.agent_id.to_string(),
                &space.to_string(),
                write.state().settings().core.texts.reason,
            )
            .await
            .map_err(agent_error)?;
            apply_agent_removal(write, approver, &member, &departure)
                .await
                .map_err(agent_error)?;
            Ok(())
        }
        .boxed()
    }
}

async fn find_target(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
    input: &AskedAgent,
    sponsor: Uuid,
) -> Result<member::Model, PersonRequestError> {
    if let Some(id) = stored_id(&input.agent) {
        return MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .by_agent(ask.space()?, id)
            .await?
            .filter(|member| input.sponsor.is_none() || member.account_id == sponsor)
            .ok_or(PersonRequestError::NotFound);
    }
    Ok(find_agent_member(
        write.transaction(),
        ask.space()?,
        sponsor,
        AgentMemberTarget::builder()
            .agent(input.agent.as_str())
            .sponsor(ask.approver.person_id.as_str())
            .build(),
    )
    .await?)
}

fn stored(request: &ControlRequest) -> Result<StoredAgent, PersonRequestError> {
    serde_json::from_value(request.arguments.clone().unwrap_or_default())
        .map_err(|error| anyhow::Error::from(error).into())
}

pub(super) fn agent_error(error: AgentMembershipError) -> PersonRequestError {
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

fn tenant_error(error: TenantError) -> PersonRequestError {
    match error {
        TenantError::Caller(error) => error.into(),
        TenantError::Database(error) => error.into(),
        TenantError::Internal(error) => error.into(),
        TenantError::NotFound => PersonRequestError::NotFound,
        other => CallerError::Refused(
            Refusal::builder()
                .kind(RefusalKind::Conflict)
                .code(other.code())
                .sentence(other.message())
                .build(),
        )
        .into(),
    }
}
