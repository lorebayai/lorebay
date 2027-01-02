use std::slice::from_ref;
use std::sync::Arc;

use anyhow::Context;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_core::{
    Allowance, ApprovalValue, CallTarget, Caller, CallerError, ChangeReading, ControlOperation,
    ControlRequest, PersonRequestEntry, PersonRequestError, ReadingLine, ResolveAsk, ResolvedAsk,
    SpaceAccessError, SpaceRole, TenantError, TextSanitizer, TokenGrant, Verdict, Write,
    WriteOperation, YieldedSecret, agent_active_in_space, change_holds,
    check_personal_token_space_membership, live_personal_token_space_name, live_space_exists,
    lock_personal_token_space_roster, lock_token_hold, person_by_id, read_role, tenants_by_id,
};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_types::{Clock, Parts, Surface, unix_millis};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{AccessError, lock_account_link, reads_only};
use super::control_operations::{gone, invalid_arguments, stored};
use super::personal_tokens::{
    NewToken, PersonalTokenError, check_token_life, create_new, lock_owner, parse_expiry_days,
    record, require_fresh_token, revoke_owned, validate,
};
use super::stored::{require_stored_id, stored_time};
use crate::messages;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::personal_token::PersonalTokenRepository;
use crate::routes::personal_tokens::{token_problem, token_records_in};

/// The personal-token operations auth owns, assembled before the library is opened.
pub fn token_control_operations(parts: &Parts) -> anyhow::Result<Vec<Arc<dyn ControlOperation>>> {
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let settings = parts
        .get::<crate::Settings>()
        .context("missing auth Settings")?;
    Ok(vec![
        Arc::new(CreateTokenOperation {
            clock: clock.clone(),
            token_name_length: settings.token_name_length,
        }),
        Arc::new(RevokeTokenOperation { clock }),
    ])
}

const TOKEN_ENDED: ErrorCode = ErrorCode {
    code: "token.ended",
    status: 409,
    title: "Token ended",
    exit_code: 1,
};

struct CreateTokenOperation {
    clock: Arc<dyn Clock>,
    token_name_length: usize,
}

struct RevokeTokenOperation {
    clock: Arc<dyn Clock>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredCreateToken {
    name: String,
    space: Option<Uuid>,
    can: TokenGrant,
    expires: String,
}

impl StoredCreateToken {
    fn as_new_token(&self) -> NewToken {
        NewToken {
            name: self.name.clone(),
            space: self.space.map(|id| id.to_string()),
            can: self.can,
            expires: self.expires.clone(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedRevoke {
    token: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredRevokeToken {
    token_id: Uuid,
}

impl ControlOperation for CreateTokenOperation {
    fn name(&self) -> &'static str {
        "create_token"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::CreateToken
    }

    fn in_space(&self) -> bool {
        false
    }

    fn step_up_page_only(&self) -> bool {
        true
    }

    fn needs_fresh_sign_in(&self) -> bool {
        true
    }

    fn step_up_clause(
        &self,
        _target: Option<&PersonRequestEntry>,
        arguments: &Value,
    ) -> Option<String> {
        arguments.get("name").and_then(Value::as_str).map(|name| {
            message!(
                messages,
                "control-approval-step-up-create-token",
                name = MessageValue::Text(name.to_owned())
            )
            .english()
        })
    }

    fn asks(
        &self,
        _place: &str,
        _target: Option<&PersonRequestEntry>,
        arguments: &Value,
    ) -> String {
        let name = arguments
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("a token");
        format!("creating the token {name}")
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        _approver: &'a Caller,
        _space: Option<&'a str>,
        _arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            require_tokens_released(write)?;
            Ok(CallTarget::None)
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        self.resolve_create(write, ask).boxed()
    }

    fn target_rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        _space: Option<&'a str>,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let stored: StoredCreateToken =
                serde_json::from_value(arguments.clone()).map_err(anyhow::Error::from)?;
            let days = parse_expiry_days(&stored.expires).map_err(token_request_error)?;
            check_token_life(write.state(), write.transaction(), approver, days)
                .await
                .map_err(token_request_error)
        }
        .boxed()
    }

    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        viewer: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        self.create_reading(write, viewer, row).boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let stored: StoredCreateToken = stored(observed)?;
            if let Allowance::Hold(held) = write
                .state()
                .token_creation_allowance(write.transaction(), caller)
                .await?
            {
                lock_token_hold(write, caller, &held).await?;
            }
            let account = require_stored_id(
                caller
                    .account_id
                    .as_deref()
                    .ok_or(PersonRequestError::NotFound)?,
            )?;
            lock_account_link(write.transaction(), account, &caller.tenant_id)
                .await
                .map_err(access_error)?;
            if let Some(space) = stored.space {
                lock_personal_token_space_roster(write, space).await?;
            }
            Ok(())
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        self.check_create(tx, row).boxed()
    }

    fn require_fresh_sign_in<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let stored: StoredCreateToken = stored(request)?;
            let Some(keyed) = write.keyed_write() else {
                return Err(PersonRequestError::Validation {
                    field: "Idempotency-Key",
                    detail: message!(messages, "auth-validation-failed-idempotency-key"),
                });
            };
            require_fresh_token(write.state(), write, approver, (&stored.name, keyed))
                .await
                .map_err(token_request_error)
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        self.apply_create(write, approver, row).boxed()
    }
}

impl CreateTokenOperation {
    async fn resolve_create(
        &self,
        write: &Write<'_>,
        ask: ResolveAsk<'_>,
    ) -> Result<ResolvedAsk, PersonRequestError> {
        let asker = ask
            .asker
            .ok_or_else(|| anyhow::anyhow!("Missing asking caller"))?;
        let input: NewToken = parse_arguments(ask.arguments)?;
        let days = validate(&input, self.token_name_length).map_err(token_request_error)?;
        let (space_id, space_name) = resolve_token_space(
            write,
            (asker, ask.approver),
            input.space.as_deref(),
            input.can,
        )
        .await?;
        check_token_life(write.state(), write.transaction(), ask.approver, days)
            .await
            .map_err(token_request_error)?;
        let owner = approver_owner(ask.approver)?;
        check_org_viewer_grant(write.transaction(), ask.approver, input.can).await?;
        let now = stored_time(unix_millis(self.clock.now()).map_err(anyhow::Error::from)?)?;
        if PersonalTokenRepository::builder()
            .connection(write.transaction())
            .build()
            .read_by_name(owner, &input.name)
            .await?
            .is_some_and(|existing| existing.expires_at > now)
        {
            return Err(token_request_error(PersonalTokenError::NameTaken));
        }
        let stored = StoredCreateToken {
            name: input.name,
            space: space_id,
            can: input.can,
            expires: input.expires,
        };
        let arguments = serde_json::to_value(&stored).map_err(anyhow::Error::from)?;
        let place = where_text(ask.space_name, space_name.as_deref());
        let values = create_approval_values(&stored, &place, days);
        Ok(ResolvedAsk::builder()
            .arguments(arguments)
            .prompt(create_token_prompt(&stored.name))
            .values(values)
            .concerns_person(true)
            .subject(None)
            .removed(TextSanitizer::new())
            .build())
    }

    async fn create_reading(
        &self,
        write: &Write<'_>,
        viewer: &Caller,
        row: &ControlRequest,
    ) -> Result<Option<ChangeReading>, PersonRequestError> {
        let stored: StoredCreateToken = stored(row)?;
        let days = parse_expiry_days(&stored.expires).map_err(token_request_error)?;
        let Some(place) =
            read_where_text(write.transaction(), write.state(), viewer, stored.space).await?
        else {
            return Ok(None);
        };
        let lines = vec![
            ReadingLine::stated(
                message!(messages, "control-approval-label-name").english(),
                stored.name.clone(),
            ),
            ReadingLine::stated(
                message!(messages, "control-approval-label-where").english(),
                place,
            ),
            ReadingLine::stated(
                message!(messages, "control-approval-label-can").english(),
                can_label(stored.can),
            ),
            ReadingLine::stated(
                message!(messages, "control-approval-label-expires").english(),
                expires_label(days),
            ),
        ];
        Ok(Some(
            ChangeReading::builder()
                .action(create_token_prompt(&stored.name))
                .lines(lines)
                .build(),
        ))
    }

    async fn check_create(
        &self,
        tx: &DatabaseTransaction,
        row: &ControlRequest,
    ) -> Result<Verdict, PersonRequestError> {
        let stored: StoredCreateToken = stored(row)?;
        let Some(person_id) = row.waits_on else {
            return Ok(gone());
        };
        let Some(link) = AccountPersonRepository::builder()
            .connection(tx)
            .build()
            .by_person(row.tenant_id, person_id)
            .await?
        else {
            return Ok(gone());
        };
        let tenant_id = row.tenant_id.to_string();
        let person_key = person_id.to_string();
        let Some(person) = person_by_id(tx, &tenant_id, &person_key)
            .await
            .map_err(tenant_error)?
            .filter(|person| person.removed_at.is_none())
        else {
            return Ok(gone());
        };
        if let Some(verdict) = check_space_verdict(
            tx,
            (person_id, row.requester_agent_id),
            stored.space,
            stored.can,
        )
        .await?
        {
            return Ok(verdict);
        }
        if stored.can == TokenGrant::ReadWrite && reads_only(&person) {
            return Ok(Verdict::Refused(token_request_error(
                PersonalTokenError::ViewerReadOnly,
            )));
        }
        let now = stored_time(unix_millis(self.clock.now()).map_err(anyhow::Error::from)?)?;
        if PersonalTokenRepository::builder()
            .connection(tx)
            .build()
            .read_by_name((link.account_id, row.tenant_id), &stored.name)
            .await?
            .is_some_and(|existing| existing.expires_at > now)
        {
            return Ok(Verdict::Refused(token_request_error(
                PersonalTokenError::NameTaken,
            )));
        }
        Ok(Verdict::Ready(None))
    }

    async fn apply_create(
        &self,
        write: &mut Write<'_>,
        approver: &Caller,
        row: &ControlRequest,
    ) -> Result<(), PersonRequestError> {
        let stored: StoredCreateToken = stored(row)?;
        let (owner, read_only) = lock_owner(write, approver)
            .await
            .map_err(token_request_error)?;
        let held = match write
            .state()
            .token_creation_allowance(write.transaction(), approver)
            .await?
        {
            Allowance::Allowed => None,
            Allowance::Hold(held) => Some(held),
            Allowance::Refused(refusal) => return Err(CallerError::Refused(refusal).into()),
            Allowance::TokenHeld(reason) => {
                return Err(CallerError::TokenHeld {
                    name: approver.token.as_ref().map(|token| token.name.clone()),
                    reason,
                }
                .into());
            }
        };
        let input = stored.as_new_token();
        let created = create_new(
            (self.token_name_length, self.clock.as_ref()),
            write,
            approver,
            (&input, None),
            (owner, read_only, held.as_ref()),
        )
        .await
        .map_err(token_request_error)?;
        record(write, approver, WriteOperation::CreateToken, &created.row);
        let token = token_records_in(
            write.transaction(),
            write.state(),
            approver,
            vec![created.row],
        )
        .await?
        .pop()
        .ok_or_else(|| anyhow::anyhow!("Missing created token"))?;
        let secret = created
            .secret
            .ok_or_else(|| anyhow::anyhow!("Missing created token secret"))?;
        write.yield_secret(
            YieldedSecret::builder()
                .secret(secret)
                .token(serde_json::to_value(&token).map_err(anyhow::Error::from)?)
                .build(),
        );
        Ok(())
    }
}

impl ControlOperation for RevokeTokenOperation {
    fn name(&self) -> &'static str {
        "revoke_token"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::RevokeToken
    }

    fn in_space(&self) -> bool {
        false
    }

    fn step_up_page_only(&self) -> bool {
        true
    }

    fn step_up_clause(
        &self,
        target: Option<&PersonRequestEntry>,
        _arguments: &Value,
    ) -> Option<String> {
        Some(match target {
            Some(entry) => message!(
                messages,
                "control-approval-step-up-revoke-token",
                name = MessageValue::Text(entry.title.clone())
            )
            .english(),
            None => message!(messages, "control-approval-step-up-revoke-token-unknown").english(),
        })
    }

    fn target<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        _reader: Option<&'a Caller>,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<PersonRequestEntry>, PersonRequestError>> {
        async move {
            let stored: StoredRevokeToken = stored(request)?;
            let Some(row) = PersonalTokenRepository::builder()
                .connection(tx)
                .build()
                .by_id(stored.token_id)
                .await?
                .filter(|row| row.tenant_id == request.tenant_id)
            else {
                return Ok(None);
            };
            Ok(Some(PersonRequestEntry {
                kind: "token".into(),
                id: row.id.to_string(),
                key: None,
                short_link: None,
                path: String::new(),
                title: row.name,
                title_code: None,
                title_values: None,
                version: Some(1),
            }))
        }
        .boxed()
    }

    fn asks(
        &self,
        _place: &str,
        target: Option<&PersonRequestEntry>,
        _arguments: &Value,
    ) -> String {
        let title = target.map_or("a token", |entry| entry.title.as_str());
        format!("revoking the token {title}")
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        _approver: &'a Caller,
        _space: Option<&'a str>,
        _arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            require_tokens_released(write)?;
            Ok(CallTarget::None)
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        self.resolve_revoke(write, ask).boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        _observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let account = require_stored_id(
                caller
                    .account_id
                    .as_deref()
                    .ok_or(PersonRequestError::NotFound)?,
            )?;
            lock_account_link(write.transaction(), account, &caller.tenant_id)
                .await
                .map_err(access_error)?;
            Ok(())
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let stored: StoredRevokeToken = stored(row)?;
            let Some(token) = PersonalTokenRepository::builder()
                .connection(tx)
                .build()
                .by_id(stored.token_id)
                .await?
                .filter(|token| token.tenant_id == row.tenant_id)
            else {
                return Ok(gone());
            };
            let now = stored_time(unix_millis(self.clock.now()).map_err(anyhow::Error::from)?)?;
            if token.ended_at.is_some() || token.expires_at <= now {
                return Ok(Verdict::AlreadyHolds(change_holds("token", "", "", "")));
            }
            Ok(Verdict::Ready(None))
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let stored: StoredRevokeToken = stored(row)?;
            let (owner, _) = lock_owner(write, approver)
                .await
                .map_err(token_request_error)?;
            let now = stored_time(unix_millis(self.clock.now()).map_err(anyhow::Error::from)?)?;
            let (row, ended) = revoke_owned(
                write.transaction(),
                owner,
                &stored.token_id.to_string(),
                now,
            )
            .await
            .map_err(token_request_error)?;
            if ended {
                record(write, approver, WriteOperation::RevokeToken, &row);
            }
            Ok(())
        }
        .boxed()
    }
}

impl RevokeTokenOperation {
    async fn resolve_revoke(
        &self,
        write: &Write<'_>,
        ask: ResolveAsk<'_>,
    ) -> Result<ResolvedAsk, PersonRequestError> {
        let asked: AskedRevoke = parse_arguments(ask.arguments)?;
        let owner = approver_owner(ask.approver)?;
        let row = PersonalTokenRepository::builder()
            .connection(write.transaction())
            .build()
            .read_owned(owner, &asked.token)
            .await?
            .ok_or(PersonRequestError::NotFound)?;
        let arguments = serde_json::to_value(StoredRevokeToken { token_id: row.id })
            .map_err(anyhow::Error::from)?;
        let request = ControlRequest::builder()
            .id(Uuid::nil())
            .tenant_id(owner.1)
            .space_id(None)
            .waits_on(Some(require_stored_id(&ask.approver.person_id)?))
            .arguments(Some(arguments.clone()))
            .build();
        match self.check(write.transaction(), &request).await? {
            Verdict::Refused(error) => return Err(error),
            Verdict::Gone { .. } => return Err(PersonRequestError::NotFound),
            Verdict::AlreadyHolds(reason) => {
                return Err(PersonRequestError::Problem(Box::new(
                    Problem::builder()
                        .code(TOKEN_ENDED)
                        .detail(reason.message(&write.state().settings().catalogs))
                        .build(),
                )));
            }
            Verdict::Ready(_) => {}
        }
        let values = vec![
            ApprovalValue::builder()
                .name(message!(messages, "control-approval-label-target").english())
                .value(row.name.clone())
                .build(),
        ];
        Ok(ResolvedAsk::builder()
            .arguments(arguments)
            .prompt(revoke_token_prompt(&row.name))
            .values(values)
            .concerns_person(true)
            .subject(None)
            .removed(TextSanitizer::new())
            .build())
    }
}

fn require_tokens_released(write: &Write<'_>) -> Result<(), PersonRequestError> {
    if !write
        .state()
        .settings()
        .released
        .contains(Surface("tokens"))
    {
        return Err(CallerError::TokensOff.into());
    }
    Ok(())
}

fn parse_arguments<T: DeserializeOwned>(
    arguments: Map<String, Value>,
) -> Result<T, PersonRequestError> {
    serde_json::from_value(Value::Object(arguments)).map_err(invalid_arguments)
}

fn approver_owner(approver: &Caller) -> Result<(Uuid, Uuid), PersonRequestError> {
    Ok((
        require_stored_id(
            approver
                .account_id
                .as_deref()
                .ok_or(CallerError::PersonRequired)?,
        )?,
        require_stored_id(&approver.tenant_id)?,
    ))
}

async fn check_org_viewer_grant(
    tx: &DatabaseTransaction,
    approver: &Caller,
    can: TokenGrant,
) -> Result<(), PersonRequestError> {
    if can != TokenGrant::ReadWrite {
        return Ok(());
    }
    let person = person_by_id(tx, &approver.tenant_id, &approver.person_id)
        .await
        .map_err(tenant_error)?
        .ok_or(PersonRequestError::NotFound)?;
    if reads_only(&person) {
        return Err(token_request_error(PersonalTokenError::ViewerReadOnly));
    }
    Ok(())
}

async fn resolve_token_space(
    write: &Write<'_>,
    (asker, approver): (&Caller, &Caller),
    space: Option<&str>,
    can: TokenGrant,
) -> Result<(Option<Uuid>, Option<String>), PersonRequestError> {
    let Some(reference) = space else {
        return Ok((None, None));
    };
    check_personal_token_space_membership(write, asker, reference)
        .await
        .map_err(|error| token_request_error(error.into()))?;
    let (id, role, name) = check_personal_token_space_membership(write, approver, reference)
        .await
        .map_err(|error| token_request_error(error.into()))?;
    if can == TokenGrant::ReadWrite && role == SpaceRole::Viewer {
        return Err(token_request_error(PersonalTokenError::ViewerReadOnly));
    }
    Ok((Some(id), Some(name)))
}

async fn check_space_verdict(
    tx: &DatabaseTransaction,
    (person_id, agent_id): (Uuid, Option<Uuid>),
    space: Option<Uuid>,
    can: TokenGrant,
) -> Result<Option<Verdict>, PersonRequestError> {
    let Some(space_id) = space else {
        return Ok(None);
    };
    if !live_space_exists(tx, space_id).await? {
        return Ok(Some(gone()));
    }
    if let Some(agent) = agent_id
        && !agent_active_in_space(tx, space_id, person_id, agent).await?
    {
        return Ok(Some(Verdict::Refused(SpaceAccessError::NotFound.into())));
    }
    let role = read_role(tx, &person_id.to_string(), &space_id.to_string()).await?;
    Ok(match role {
        None => Some(Verdict::Refused(SpaceAccessError::NotFound.into())),
        Some(SpaceRole::Viewer) if can == TokenGrant::ReadWrite => Some(Verdict::Refused(
            token_request_error(PersonalTokenError::ViewerReadOnly),
        )),
        _ => None,
    })
}

async fn read_where_text(
    tx: &DatabaseTransaction,
    library: &lorebay_core::LibraryState,
    viewer: &Caller,
    space: Option<Uuid>,
) -> Result<Option<String>, PersonRequestError> {
    let tenant = tenants_by_id(tx, from_ref(&viewer.tenant_id))
        .await
        .map_err(anyhow::Error::from)?
        .remove(&viewer.tenant_id)
        .ok_or(PersonRequestError::NotFound)?;
    let Some(space_id) = space else {
        return Ok(Some(tenant.name));
    };
    let space_name = live_personal_token_space_name(
        tx,
        &viewer.tenant_id,
        space_id,
        &library.settings().catalogs,
    )
    .await?;
    Ok(space_name.map(|name| where_text(&tenant.name, Some(&name))))
}

fn where_text(namespace: &str, space: Option<&str>) -> String {
    match space {
        Some(space) => format!("{namespace} · {space}"),
        None => namespace.to_owned(),
    }
}

fn create_approval_values(
    stored: &StoredCreateToken,
    place: &str,
    days: i64,
) -> Vec<ApprovalValue> {
    vec![
        ApprovalValue::builder()
            .name(message!(messages, "control-approval-label-name").english())
            .value(stored.name.clone())
            .build(),
        ApprovalValue::builder()
            .name(message!(messages, "control-approval-label-where").english())
            .value(place)
            .build(),
        ApprovalValue::builder()
            .name(message!(messages, "control-approval-label-can").english())
            .value(can_label(stored.can))
            .build(),
        ApprovalValue::builder()
            .name(message!(messages, "control-approval-label-expires").english())
            .value(expires_label(days))
            .build(),
    ]
}

fn can_label(can: TokenGrant) -> String {
    match can {
        TokenGrant::Read => message!(messages, "control-approval-can-read").english(),
        TokenGrant::ReadWrite => message!(messages, "control-approval-can-read-write").english(),
    }
}

fn expires_label(days: i64) -> String {
    message!(
        messages,
        "control-approval-expires-days",
        days = MessageValue::Count(days)
    )
    .english()
}

fn create_token_prompt(name: &str) -> String {
    message!(
        messages,
        "control-approval-create-token-prompt",
        name = MessageValue::Text(name.to_owned())
    )
    .english()
}

fn revoke_token_prompt(name: &str) -> String {
    message!(
        messages,
        "control-approval-revoke-token-prompt",
        name = MessageValue::Text(name.to_owned())
    )
    .english()
}

fn token_request_error(error: PersonalTokenError) -> PersonRequestError {
    match error {
        PersonalTokenError::Caller(error) => error.into(),
        PersonalTokenError::Space(error) => error.into(),
        PersonalTokenError::Tenant(error) => SpaceAccessError::from(error).into(),
        PersonalTokenError::Database(error) => error.into(),
        PersonalTokenError::Internal(error) => error.into(),
        other => PersonRequestError::Problem(Box::new(token_problem(other).into_problem())),
    }
}

fn access_error(error: AccessError) -> PersonRequestError {
    match error {
        AccessError::Tenant(error) => SpaceAccessError::from(error).into(),
        AccessError::Database(error) => error.into(),
        AccessError::Internal(error) => error.into(),
        other => anyhow::Error::from(other).into(),
    }
}

fn tenant_error(error: TenantError) -> PersonRequestError {
    SpaceAccessError::from(error).into()
}
