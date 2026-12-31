use std::collections::{BTreeMap, HashSet};
use std::time::SystemTime;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, Utc};
use lorebay_core::{
    ACCOUNT_CONTENT_ERASED, LibraryState, OperationWriteRecord, OperatorRecord, RecordRef, Refs,
    WriteOperation, erase_record_field,
};
use lorebay_database::Database;
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait,
    QueryFilter, QuerySelect, QueryTrait, Set,
};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account::account_scoped_record;
use super::operator::{OperatorAct, OperatorActState, OperatorCommand, account_language, map_act};
use super::operator_org::OperatorRecipient;
use super::write::{PreparedWrite, finish_write};
use crate::entity::{account, operator_act, operator_act_recipient};
use crate::notification_reads::{agent_sponsors_in, notification_accounts_in};
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::operator_act::OperatorActRepository;
use crate::repository::operator_act_recipient::{
    MessageRecipientState, OperatorActRecipientRepository,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EraseOperatorRecordInput {
    pub record: OperatorRecord,
    pub field: String,
    pub by_name: String,
    pub reason: String,
    pub now: SystemTime,
}

/// An unfinished erase, or the latest completed one, for preview and resume.
pub async fn previous_record_erase(
    db: &impl ConnectionTrait,
    record: &OperatorRecord,
    field: &str,
    unjournaled: &[Uuid],
) -> Result<Option<OperatorAct>> {
    Ok(OperatorActRepository::builder()
        .connection(db)
        .build()
        .record_erase(record.tenant_id, record.db_id, field, unjournaled)
        .await?
        .map(map_act))
}

/// Durable `record_erase` acts for `target` and `field` with whether each has pending notices.
pub async fn record_erase_acts_for_target(
    db: &impl ConnectionTrait,
    target: Uuid,
    field: &str,
) -> Result<Vec<(OperatorAct, bool)>> {
    let acts = OperatorActRepository::builder()
        .connection(db)
        .build()
        .record_erase_acts_for_target(target, field)
        .await?;
    let ids: Vec<_> = acts.iter().map(|act| act.id).collect();
    let pending: HashSet<_> = OperatorActRecipientRepository::builder()
        .connection(db)
        .build()
        .for_acts(&ids)
        .await?
        .into_iter()
        .filter(|(_, _, state)| state == "pending")
        .map(|(act_id, _, _)| act_id)
        .collect();
    Ok(acts
        .into_iter()
        .map(|act| {
            let has_pending = pending.contains(&act.id);
            (map_act(act), has_pending)
        })
        .collect())
}

/// Rewrites Core and commits the act, audience and private Inbox notices in the same transaction.
pub async fn erase_operator_record(
    database: &Database,
    library: &LibraryState,
    input: EraseOperatorRecordInput,
) -> Result<OperatorAct> {
    let tx = database.begin_write().await?;
    let outcome = erase_in(library, &tx, &input).await;
    finish_write(library, tx, outcome, "operator record erase").await
}

/// Reads only pending recipients that still have a verified address and aren't being deleted.
pub async fn record_erase_mail_recipients(
    database: &Database,
    act: Uuid,
) -> Result<Vec<OperatorRecipient>> {
    use operator_act_recipient::{Column as R, Entity as Recipients};
    let ids = Recipients::find()
        .select_only()
        .column(R::AccountId)
        .filter(R::ActId.eq(act))
        .filter(R::State.eq("pending"))
        .into_query();
    let accounts = account::Entity::find()
        .filter(account::Column::Id.in_subquery(ids))
        .filter(account::Column::EmailVerifiedAt.is_not_null())
        .filter(account::Column::Email.is_not_null())
        .all(database.connection())
        .await?;
    let ids: Vec<_> = accounts.iter().map(|a| a.id).collect();
    let deleting = AccountChangeRepository::builder()
        .connection(database.connection())
        .build()
        .deleting_by_accounts(&ids)
        .await?;
    Ok(accounts
        .into_iter()
        .filter(|a| !deleting.contains(&a.id))
        .filter_map(|a| {
            Some(OperatorRecipient {
                account_id: a.id,
                language: account_language(&a),
                address: a.email?,
            })
        })
        .collect())
}

/// Marks a sent notice, or one that needs no email, without changing its fixed creation time.
pub async fn finish_record_erase_notice(
    database: &Database,
    library: &LibraryState,
    ids: (Uuid, Uuid),
    now: SystemTime,
) -> Result<()> {
    let tx = database.begin_write().await?;
    let result = async {
        OperatorActRecipientRepository::builder()
            .connection(&tx)
            .build()
            .set_state(
                ids,
                (MessageRecipientState::Pending, MessageRecipientState::Sent),
                DateTime::<Utc>::from(now).fixed_offset(),
            )
            .await?;
        Ok::<_, anyhow::Error>(PreparedWrite::empty(()))
    }
    .await;
    finish_write(library, tx, result, "operator erase notice sent").await
}

async fn erase_in(
    library: &LibraryState,
    tx: &DatabaseTransaction,
    input: &EraseOperatorRecordInput,
) -> Result<PreparedWrite<OperatorAct>> {
    let act_id = Uuid::now_v7();
    let at = DateTime::<Utc>::from(input.now).fixed_offset();
    let outcome = library
        .run_write_in_transaction(tx, async |write| {
            erase_record_field(
                write,
                &input.record,
                &input.field,
                (act_id, at.timestamp_millis()),
            )
            .await
        })
        .await?;
    let mut people = outcome.value.people;
    if let Some(agent) = outcome.value.writer_agent {
        people.extend(agent_sponsors_in(tx, &[agent]).await?.into_values());
    }
    let accounts: HashSet<_> = notification_accounts_in(tx, input.record.tenant_id, &people)
        .await?
        .into_values()
        .collect();
    let ids: Vec<_> = accounts.into_iter().collect();
    let deleting = AccountChangeRepository::builder()
        .connection(tx)
        .build()
        .deleting_by_accounts(&ids)
        .await?;
    let ids: Vec<_> = ids
        .into_iter()
        .filter(|id| !deleting.contains(id))
        .collect();
    let act = operator_act::ActiveModel {
        id: Set(act_id),
        command: Set(OperatorCommand::RecordErase.to_value()),
        state: Set(OperatorActState::Done.to_value()),
        tenant_id: Set(Some(input.record.tenant_id)),
        target_kind: Set(Some(input.record.kind.clone())),
        target_id: Set(Some(input.record.db_id)),
        field: Set(Some(input.field.clone())),
        by_name: Set(input.by_name.clone()),
        reason: Set(input.reason.clone()),
        created_at: Set(at),
        updated_at: Set(at),
        ..Default::default()
    }
    .insert(tx)
    .await?;
    let mut records = outcome.records;
    records.extend(erase_notices(tx, act_id, ids, at).await?);
    Ok(PreparedWrite {
        value: map_act(act),
        records,
        erasure_records: outcome.erasure_records,
        rate_limit_reservation: None,
    })
}

async fn erase_notices(
    tx: &DatabaseTransaction,
    act_id: Uuid,
    ids: Vec<Uuid>,
    at: DateTime<FixedOffset>,
) -> Result<Vec<OperationWriteRecord>> {
    let rows = ids
        .iter()
        .map(|account_id| operator_act_recipient::ActiveModel {
            act_id: Set(act_id),
            account_id: Set(*account_id),
            state: Set("pending".into()),
            created_at: Set(at),
            updated_at: Set(at),
        })
        .collect();
    OperatorActRecipientRepository::builder()
        .connection(tx)
        .build()
        .insert_many(rows)
        .await?;
    let mut records = Vec::new();
    for id in ids {
        let mut record =
            account_scoped_record(WriteOperation::AddAccountEvent, id, "operator_act", act_id);
        record.event_kind = Some(ACCOUNT_CONTENT_ERASED);
        record.refs = vec![
            Refs::builder()
                .record(Some(
                    RecordRef::builder().kind("operator_act").id(act_id).build(),
                ))
                .build(),
        ];
        record.metadata = BTreeMap::from([("operator_act".into(), json!(act_id))]);
        record.occurred_at = Some(at.to_utc());
        records.push(record);
    }
    Ok(records)
}
