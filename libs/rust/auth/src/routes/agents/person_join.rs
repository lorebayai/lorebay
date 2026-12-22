use lorebay_core::{
    CallTarget, Caller, SpaceMember, SpaceMemberError, WriteCall, WriteOperation, Written,
    join_space_at_in, read_space_member, resolve_person_join_space, write_once,
};
use lorebay_http::{
    IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest, RouteCall,
    WriteOutcome,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::space_problem;
use crate::{
    AuthState,
    problem::{AuthProblem, internal_problem, not_found_problem},
};

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(
    deny_unknown_fields,
    try_from = "serde_json::Map<String, serde_json::Value>"
)]
pub(super) struct PersonJoinRequest {}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct PersonJoinResponse {
    outcome: WriteOutcome,
    #[serde(rename = "type")]
    kind: &'static str,
    username: String,
    name: String,
    role: &'static str,
    #[schema(required = true)]
    space_role_cap: Option<JoinRoleCap>,
    through_reach: bool,
}

impl TryFrom<serde_json::Map<String, serde_json::Value>> for PersonJoinRequest {
    type Error = &'static str;

    fn try_from(body: serde_json::Map<String, serde_json::Value>) -> Result<Self, Self::Error> {
        if body.is_empty() {
            Ok(Self {})
        } else {
            Err("A person join takes an empty object.")
        }
    }
}

impl From<SpaceMember> for PersonJoinResponse {
    fn from(member: SpaceMember) -> Self {
        Self {
            outcome: WriteOutcome::Done,
            kind: "human",
            username: member.username,
            name: member.name,
            role: member.role.as_str(),
            space_role_cap: member.space_role_cap.map(|cap| JoinRoleCap {
                role: cap.role.as_str(),
                set_by: cap.set_by,
            }),
            through_reach: member.through_reach,
        }
    }
}

impl From<SpaceMemberError> for AuthProblem {
    fn from(error: SpaceMemberError) -> Self {
        match error {
            SpaceMemberError::Access(error) => space_problem(error),
            SpaceMemberError::Caller(error) => error.into(),
            SpaceMemberError::NotFound => not_found_problem().into(),
            error => internal_problem(&error, "person join failed").into(),
        }
    }
}

pub(super) async fn join_person(
    state: &AuthState,
    caller: &Caller,
    reference: &str,
    key: Option<IdempotencyKey>,
    request: &PersonJoinRequest,
) -> Result<PersonJoinResponse, AuthProblem> {
    let id = resolve_person_join_space(&state.library, caller, reference).await?;
    let person = Uuid::parse_str(caller.person_id()).map_err(anyhow::Error::from)?;
    let keyed = key
        .map(|key| join_key(state, caller, id, key, request))
        .transpose()?;
    let canonical = id.to_string();
    let call = WriteCall::builder()
        .caller(caller)
        .keyed(keyed.as_ref())
        .operation(WriteOperation::JoinSpace)
        .target(CallTarget::Space(&canonical))
        .build();
    let joined = write_once(&state.library, call, async |write| {
        let member = join_space_at_in(write, caller, &canonical, id).await?;
        let outcome = RecordedOutcome::builder()
            .status(200_u16)
            .result_ids(vec![id, person])
            .build();
        Ok::<_, AuthProblem>((member, outcome))
    })
    .await?;
    let member = match joined {
        Written::First(member) => member,
        Written::Repeated(outcome) => {
            let [space, person] = outcome.result_ids.as_slice() else {
                return Err(anyhow::anyhow!("Invalid recorded join outcome").into());
            };
            read_space_member(
                &state.library,
                caller,
                &space.to_string(),
                &person.to_string(),
            )
            .await?
        }
    };
    Ok(member.into())
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct JoinRoleCap {
    role: &'static str,
    set_by: String,
}

fn join_key(
    state: &AuthState,
    caller: &Caller,
    id: Uuid,
    key: IdempotencyKey,
    request: &PersonJoinRequest,
) -> Result<KeyedWrite, AuthProblem> {
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/namespaces/{namespace}/spaces/{space}/join")
        .tenant_id(Uuid::parse_str(&caller.tenant_id).map_err(anyhow::Error::from)?)
        .object_ids(vec![id])
        .build();
    let account = caller
        .account_id
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Missing account ID"))?;
    let digest = RequestDigest::of(&call, request).map_err(anyhow::Error::from)?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(
            Uuid::parse_str(account).map_err(anyhow::Error::from)?,
        ))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}
