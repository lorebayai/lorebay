use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Message, message};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::Deserialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;

use super::control_operations::{
    ControlOperation, ControlRequest, ResolveAsk, ResolvedAsk, Verdict, lock_request_and_space,
    parse, row_space,
};
use super::knowledge::readable_entry;
use super::knowledge_erase::{
    confirm_name, erase_knowledge_locked, erase_preview, erased_reason, require_erase_owner,
};
use super::knowledge_erase_version::remaining_content;
use super::person_request_list::approval_values;
use super::request_routing::lock_control_caller;
use super::space_access::{READ_ROLES, check_space_membership};
use crate::entity::space_knowledge;
use crate::messages;
use crate::repository::{
    KnowledgeRepository, MemberRepository, PersonRequestRepository, PinLockRepository,
};
use crate::{
    ApprovalValue, CallTarget, Caller, EraseKnowledgeInput, KnowledgeError, KnowledgeTarget,
    PersonRequestEntry, PersonRequestError, StoredReason, TextSanitizer, Write, WriteOperation,
};

pub(super) struct EraseKnowledge;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct EraseArguments {
    entry: String,
    name: String,
    #[serde(default)]
    #[builder(default = None)]
    version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredEraseArguments {
    entry: String,
    name: String,
    #[builder(default = None)]
    version: Option<i64>,
    #[serde(default)]
    #[builder(default = false)]
    erases_entry: bool,
}

impl ControlOperation for EraseKnowledge {
    fn name(&self) -> &'static str {
        "erase_knowledge"
    }
    fn operation(&self) -> WriteOperation {
        WriteOperation::EraseKnowledge
    }
    fn asks(
        &self,
        _place: &str,
        _target: Option<&PersonRequestEntry>,
        arguments: &Value,
    ) -> String {
        format!(
            "erasing {} for good",
            erasure_subject(
                arguments["name"].as_str().unwrap_or_default(),
                arguments["version"].as_i64()
            )
        )
    }
    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: Option<&'a str>,
        _arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            let space = space.ok_or(PersonRequestError::NotFound)?;
            let found =
                check_space_membership(write.access(), approver, space, READ_ROLES, false).await?;
            require_erase_owner(&found.space, found.role)?;
            Ok(CallTarget::Space(space))
        }
        .boxed()
    }
    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let space = ask.space()?.to_string();
            let args: EraseArguments = parse(ask.arguments)?;
            let target = KnowledgeTarget::from_reference(args.entry.clone())
                .map_err(KnowledgeError::from)?;
            let entries = KnowledgeRepository::builder()
                .connection(write.transaction())
                .build();
            let entry = readable_entry(
                &entries,
                &ask.approver.tenant_id,
                &space,
                &target,
                ask.approver,
            )
            .await?
            .filter(|entry| {
                (entry.deleted_at.is_none() || args.version.is_some())
                    && entry.latest_version.is_some()
            })
            .ok_or(KnowledgeError::NotFound)?;
            confirm_name(&entry, Some(&args.name))?;
            let preview = erase_preview(write.transaction(), &entry, args.version).await?;
            let values: Vec<_> = preview
                .words()
                .into_iter()
                .map(|words| {
                    ApprovalValue::builder()
                        .name("Erases")
                        .value(words.english())
                        .build()
                })
                .collect();
            Ok(ResolvedAsk::builder()
                .arguments(
                    json!({"entry":entry.id,"name":args.name,"version":args.version,
                    "erases_entry":preview.erases_entry}),
                )
                .prompt(format!(
                    "Erase {} for good",
                    erasure_subject(&args.name, args.version)
                ))
                .values(values)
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
        observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let space = row_space(observed)?;
            lock_control_caller(write, caller).await?;
            PinLockRepository(write.transaction())
                .lock(observed.tenant_id, space)
                .await?;
            MemberRepository::builder()
                .connection(write.transaction())
                .build()
                .lock_space(&space.to_string())
                .await?;
            lock_request_and_space(write, space, observed.id).await?;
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
            let args = stored_arguments(row)?;
            let target =
                KnowledgeTarget::from_reference(args.entry).map_err(KnowledgeError::from)?;
            let Some(entry) =
                find_entry(tx, &row_space(row)?.to_string(), &target, args.version).await?
            else {
                return Ok(Verdict::Gone {
                    cause: "knowledge_erased",
                    words: erased_reason(),
                });
            };
            if let Some(number) = args.version.filter(|_| !args.erases_entry)
                && remaining_content(tx, entry.id, number).await?.is_none()
            {
                return Ok(Verdict::Gone {
                    cause: "knowledge.erasure_scope_expanded",
                    words: StoredReason::coded(
                        "knowledge.erasure_scope_expanded",
                        message!(messages, "knowledge-erasure-scope-expanded"),
                    ),
                });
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
            let args = stored_arguments(row)?;
            let result = erase_knowledge_locked(
                write,
                approver,
                &row_space(row)?.to_string(),
                EraseKnowledgeInput {
                    version: args.version,
                    target: KnowledgeTarget::from_reference(args.entry)
                        .map_err(KnowledgeError::from)?,
                    confirm: true,
                    name: Some(args.name),
                },
            )
            .await?;
            if let Some(notice) = result.notice {
                save_erasure_notice(write, row, notice).await?;
            }
            Ok(())
        }
        .boxed()
    }
}

async fn save_erasure_notice(
    write: &Write<'_>,
    row: &ControlRequest,
    notice: Message,
) -> Result<(), PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let stored = requests
        .by_id(&row.id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let mut values = approval_values(stored.values.as_ref()).map_err(anyhow::Error::from)?;
    values.push(
        ApprovalValue::builder()
            .name(message!(messages, "knowledge-erase-outcome").english())
            .value(notice.english())
            .build(),
    );
    let mut active = stored.into_active_model();
    active.values = Set(Some(
        serde_json::to_value(values).map_err(anyhow::Error::from)?,
    ));
    requests.update(active).await?;
    Ok(())
}

fn stored_arguments(row: &ControlRequest) -> Result<StoredEraseArguments, PersonRequestError> {
    let mut args: StoredEraseArguments =
        serde_json::from_value(row.arguments.clone().unwrap_or_default())
            .map_err(anyhow::Error::from)?;
    args.erases_entry |= args.version.is_none();
    Ok(args)
}

async fn find_entry(
    tx: &DatabaseTransaction,
    space: &str,
    target: &KnowledgeTarget,
    number: Option<i64>,
) -> Result<Option<space_knowledge::Model>, PersonRequestError> {
    let entry = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .target(space, target, false)
        .await?
        .filter(|entry| entry.latest_version.is_some());
    if let (Some(entry), Some(number)) = (&entry, number) {
        let version = crate::repository::KnowledgeVersionRepository::builder()
            .connection(tx)
            .build()
            .find_by_number(&entry.id.to_string(), number)
            .await?;
        if version.is_none_or(|version| version.erased_at.is_some()) {
            return Ok(None);
        }
    }
    Ok(entry)
}

fn erasure_subject(name: &str, version: Option<i64>) -> String {
    version.map_or_else(|| name.to_owned(), |number| format!("v{number} of {name}"))
}
