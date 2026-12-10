use std::collections::BTreeSet;
use std::fmt::Display;
use std::str::FromStr;
use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_core::LiveBus;
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, Select, TryGetable, Value as Bound,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::INBOX_KIND;
use crate::code_allocation::lock_counted_accounts;
use crate::delivery::ACCOUNT_RECIPIENT;
use crate::entity::{
    digest_setting, notification as update, notification_batch_window as window,
    notification_code as code, notification_code_length as counter,
    notification_delivery as intent, notification_preference as preference,
    notification_read as read, notification_relay_item as relay_item,
};
use crate::pipeline::publish;
use crate::repository::notification_code::NotificationCodeRows;
use crate::retention::hold_disappeared;

// TODO(#597): register with the server's erasure registry.
/// Purges the notification rows of a deleted tenant, space, record or file, and every row of a deleted account.
pub fn purge_functions(bus: Arc<dyn LiveBus>) -> Vec<Arc<dyn PurgeFunction>> {
    [
        ScopeKind::File,
        ScopeKind::Record,
        ScopeKind::Space,
        ScopeKind::Tenant,
    ]
    .into_iter()
    .map(|kind| {
        Arc::new(ScopePurge {
            kind,
            bus: bus.clone(),
        }) as Arc<dyn PurgeFunction>
    })
    .chain([Arc::new(AccountPurge) as Arc<dyn PurgeFunction>])
    .collect()
}

const NAME: &str = "notifications.rows";
// Retention's batch: every ID list a step binds stays below SQLite's 999 parameters.
const STEP_ROWS: u64 = 250;
const ACCOUNT_STAGES: u8 = 7;
const SCOPE_STAGES: u8 = 2;
const TENANT_STAGES: u8 = 4;

/// A purge's tables, numbered from 1 in the order its steps remove them.
trait Stages: Sync {
    fn last(&self) -> u8;

    /// Removes up to `room` of the stage's rows past the cursor, in key order.
    fn remove<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        id: Uuid,
        at: Cursor<'a>,
        room: u64,
    ) -> BoxFuture<'a, Result<Removed, StorageError>>;
}

/// How far one stage got within a step's rows.
enum Removed {
    /// The stage has no rows left; the count is spent from the step's rows.
    All(u64),
    /// The step's rows ran out with rows left after this key.
    Until(String),
}

/// A stage and, once past its start, the last key removed from it.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Cursor<'a> {
    stage: u8,
    after: Option<&'a str>,
}

/// Removes a deleted tenant's, space's, record's or file's updates and intents, then a tenant's relay items and windows.
/// A tenant deletion's own notice sits in each member's Personal namespace, outside the tenant, so it stays.
struct ScopePurge {
    kind: ScopeKind,
    bus: Arc<dyn LiveBus>,
}

/// Removes a deleted account's rows after locking its code counter, email rows in the tenant purge's order, then its own settings; no Inbox is left to hint.
struct AccountPurge;

impl PurgeFunction for ScopePurge {
    fn name(&self) -> &'static str {
        NAME
    }

    fn scope_kind(&self) -> ScopeKind {
        self.kind
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        unsplit()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        advance(self, tx, request).boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        replayed()
    }
}

impl Stages for ScopePurge {
    fn last(&self) -> u8 {
        if self.kind == ScopeKind::Tenant {
            TENANT_STAGES
        } else {
            SCOPE_STAGES
        }
    }

    fn remove<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        id: Uuid,
        at: Cursor<'a>,
        room: u64,
    ) -> BoxFuture<'a, Result<Removed, StorageError>> {
        async move {
            match at.stage {
                1 => self.remove_updates(tx, id, at, room).await,
                2 => {
                    let columns = [
                        intent::Column::TenantId,
                        intent::Column::SpaceId,
                        intent::Column::RecordId,
                        intent::Column::OutermostId,
                    ];
                    let filter = under(self.kind, id, columns);
                    remove_keyed::<intent::Entity, Uuid>(tx, intent::Column::Id, filter, at, room)
                        .await
                }
                3 => {
                    let filter = Condition::all().add(relay_item::Column::TenantId.eq(id));
                    let key = relay_item::Column::Id;
                    remove_keyed::<relay_item::Entity, Uuid>(tx, key, filter, at, room).await
                }
                4 => {
                    let filter = Condition::all().add(window::Column::TenantId.eq(id));
                    remove_keyed::<window::Entity, Uuid>(tx, window::Column::Id, filter, at, room)
                        .await
                }
                _ => Err(StorageError::Corrupt),
            }
        }
        .boxed()
    }
}

impl ScopePurge {
    async fn remove_updates(
        &self,
        tx: &DatabaseTransaction,
        id: Uuid,
        at: Cursor<'_>,
        room: u64,
    ) -> Result<Removed, StorageError> {
        let columns = [
            update::Column::TenantId,
            update::Column::SpaceId,
            update::Column::RecordId,
            update::Column::OutermostId,
        ];
        let query = update::Entity::find()
            .select_only()
            .columns([update::Column::Id, update::Column::AccountId])
            .filter(under(self.kind, id, columns));
        let rows: Vec<(Uuid, Uuid)> =
            page::<update::Entity, Uuid>(query, update::Column::Id, at.after, room)?
                .into_tuple()
                .all(tx)
                .await
                .map_err(database_error)?;
        let (rows, rest) = within(rows, room);
        if !rows.is_empty() {
            self.delete_updates(tx, &rows).await?;
        }
        let ids: Vec<_> = rows.into_iter().map(|(id, _)| id).collect();
        Ok(removed(&ids, rest))
    }

    /// In retention's lock order, deletes every generation, clears read state, holds codes and hints each account once.
    async fn delete_updates(
        &self,
        tx: &DatabaseTransaction,
        rows: &[(Uuid, Uuid)],
    ) -> Result<(), StorageError> {
        // An update's ID repeats once per generation.
        let ids: BTreeSet<_> = rows.iter().map(|&(id, _)| id).collect();
        let accounts: BTreeSet<_> = rows.iter().map(|&(_, account)| account).collect();
        lock_counted_accounts(tx, &accounts)
            .await
            .map_err(database_error)?;
        NotificationCodeRows::new(tx)
            .lock_codes(&ids.iter().copied().collect::<Vec<_>>())
            .await
            .map_err(database_error)?;
        update::Entity::delete_many()
            .filter(update::Column::Id.is_in(ids.iter().copied()))
            .exec(tx)
            .await
            .map_err(database_error)?;
        hold_disappeared(tx, ids).await.map_err(database_error)?;
        // The purge job never drains the bus; the hints wait in the live outbox for the next drain.
        publish(&*self.bus, tx, accounts, INBOX_KIND)
            .await
            .map_err(StorageError::Other)
    }
}

impl PurgeFunction for AccountPurge {
    fn name(&self) -> &'static str {
        NAME
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Account
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        unsplit()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            lock_counted_accounts(tx, &BTreeSet::from([request.scope.id]))
                .await
                .map_err(database_error)?;
            advance(self, tx, request).await
        }
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        replayed()
    }
}

impl Stages for AccountPurge {
    fn last(&self) -> u8 {
        ACCOUNT_STAGES
    }

    fn remove<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        id: Uuid,
        at: Cursor<'a>,
        room: u64,
    ) -> BoxFuture<'a, Result<Removed, StorageError>> {
        async move {
            match at.stage {
                1..=3 => remove_inbox(tx, id, at, room).await,
                4..=6 => remove_email(tx, id, at, room).await,
                ACCOUNT_STAGES => remove_settings(tx, id).await.map_err(database_error),
                _ => Err(StorageError::Corrupt),
            }
        }
        .boxed()
    }
}

// One range purges a scope's rows in stage order, so no request carries an upper key.
fn unsplit<'a>() -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
    async { Ok(Vec::new()) }.boxed()
}

// A journal replay restores the tombstone and its purge row, which runs the purge again.
fn replayed<'a>() -> BoxFuture<'a, Result<(), StorageError>> {
    async { Ok(()) }.boxed()
}

/// Works the stages from the request's key until the step's rows run out or the last stage ends.
async fn advance(
    stages: &dyn Stages,
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
) -> Result<PurgeStep, StorageError> {
    let mut at = resume(request.from, stages.last())?;
    let mut room = STEP_ROWS;
    loop {
        match stages.remove(tx, request.scope.id, at, room).await? {
            Removed::Until(key) => return Ok(pending(format!("{}:{key}", at.stage))),
            Removed::All(_) if at.stage == stages.last() => {
                return Ok(PurgeStep {
                    done: true,
                    last_key: None,
                });
            }
            Removed::All(count) => room = room.saturating_sub(count),
        }
        at = Cursor {
            stage: at.stage + 1,
            after: None,
        };
        // `<stage>:` sorts after every key of the stage before it.
        if room == 0 {
            return Ok(pending(format!("{}:", at.stage)));
        }
    }
}

fn pending(last_key: String) -> PurgeStep {
    PurgeStep {
        done: false,
        last_key: Some(last_key),
    }
}

/// Reads `<stage>:<key>`, where an empty key starts the stage.
fn resume(from: Option<&str>, last: u8) -> Result<Cursor<'_>, StorageError> {
    let Some(from) = from else {
        return Ok(Cursor {
            stage: 1,
            after: None,
        });
    };
    let (stage, after) = from.split_once(':').ok_or(StorageError::Corrupt)?;
    let stage = stage.parse().map_err(|_| StorageError::Corrupt)?;
    if !(1..=last).contains(&stage) {
        return Err(StorageError::Corrupt);
    }
    Ok(Cursor {
        stage,
        after: (!after.is_empty()).then_some(after),
    })
}

/// The account's updates, read state and codes.
async fn remove_inbox(
    tx: &DatabaseTransaction,
    account: Uuid,
    at: Cursor<'_>,
    room: u64,
) -> Result<Removed, StorageError> {
    match at.stage {
        1 => {
            let filter = Condition::all().add(update::Column::AccountId.eq(account));
            remove_keyed::<update::Entity, Uuid>(tx, update::Column::Id, filter, at, room).await
        }
        2 => {
            let filter = Condition::all().add(read::Column::AccountId.eq(account));
            let key = read::Column::NotificationId;
            remove_keyed::<read::Entity, Uuid>(tx, key, filter, at, room).await
        }
        _ => {
            let filter = Condition::all().add(code::Column::AccountId.eq(account));
            remove_keyed::<code::Entity, String>(tx, code::Column::Code, filter, at, room).await
        }
    }
}

/// The account's intents, relay items and batching windows, in the tenant purge's order.
async fn remove_email(
    tx: &DatabaseTransaction,
    account: Uuid,
    at: Cursor<'_>,
    room: u64,
) -> Result<Removed, StorageError> {
    match at.stage {
        4 => {
            let filter = Condition::all()
                .add(intent::Column::RecipientKind.eq(ACCOUNT_RECIPIENT))
                .add(intent::Column::RecipientId.eq(account));
            remove_keyed::<intent::Entity, Uuid>(tx, intent::Column::Id, filter, at, room).await
        }
        5 => {
            let filter = Condition::all().add(relay_item::Column::AccountId.eq(account));
            let key = relay_item::Column::Id;
            remove_keyed::<relay_item::Entity, Uuid>(tx, key, filter, at, room).await
        }
        _ => {
            let filter = Condition::all().add(window::Column::AccountId.eq(account));
            remove_keyed::<window::Entity, Uuid>(tx, window::Column::Id, filter, at, room).await
        }
    }
}

/// The account's code counter, preferences and digest setting: a handful of rows at most.
async fn remove_settings(tx: &DatabaseTransaction, account: Uuid) -> Result<Removed, DbErr> {
    let counters = counter::Entity::delete_many()
        .filter(counter::Column::AccountId.eq(account))
        .exec(tx)
        .await?;
    let preferences = preference::Entity::delete_many()
        .filter(preference::Column::AccountId.eq(account))
        .exec(tx)
        .await?;
    let digests = digest_setting::Entity::delete_many()
        .filter(digest_setting::Column::AccountId.eq(account))
        .exec(tx)
        .await?;
    Ok(Removed::All(
        counters.rows_affected + preferences.rows_affected + digests.rows_affected,
    ))
}

/// Deletes up to `room` of the filtered rows past the cursor, in key order.
async fn remove_keyed<E, K>(
    tx: &DatabaseTransaction,
    key: E::Column,
    filter: Condition,
    at: Cursor<'_>,
    room: u64,
) -> Result<Removed, StorageError>
where
    E: EntityTrait,
    K: Clone + Display + FromStr + Into<Bound> + PartialEq + TryGetable,
{
    let query = E::find().select_only().column(key).filter(filter.clone());
    let keys: Vec<K> = page::<E, K>(query, key, at.after, room)?
        .into_tuple()
        .all(tx)
        .await
        .map_err(database_error)?;
    let (mut keys, rest) = within(keys, room);
    let progress = removed(&keys, rest);
    // An update's ID repeats once per generation, and the key order keeps repeats together.
    keys.dedup();
    if !keys.is_empty() {
        E::delete_many()
            .filter(filter)
            .filter(key.is_in(keys))
            .exec(tx)
            .await
            .map_err(database_error)?;
    }
    Ok(progress)
}

/// Orders by `key` past `after` and reads one row beyond `room`, to see whether the stage goes on.
fn page<E, K>(
    query: Select<E>,
    key: E::Column,
    after: Option<&str>,
    room: u64,
) -> Result<Select<E>, StorageError>
where
    E: EntityTrait,
    K: FromStr + Into<Bound>,
{
    let mut query = query.order_by_asc(key).limit(room + 1);
    if let Some(after) = after {
        let after = K::from_str(after).map_err(|_| StorageError::Corrupt)?;
        query = query.filter(key.gt(after));
    }
    Ok(query)
}

fn within<T>(mut rows: Vec<T>, room: u64) -> (Vec<T>, bool) {
    let rest = rows.len() as u64 > room;
    rows.truncate(room as usize);
    (rows, rest)
}

fn removed<K: Display>(keys: &[K], rest: bool) -> Removed {
    match keys.last() {
        Some(last) if rest => Removed::Until(last.to_string()),
        _ => Removed::All(keys.len() as u64),
    }
}

/// Keeps the database error in the chain, as storage's own purges do.
fn database_error(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}

/// A deleted tenant's or space's own rows, or a record's or file's: those naming it as record or outermost record.
fn under<C: ColumnTrait>(
    kind: ScopeKind,
    id: Uuid,
    [tenant, space, record, outermost]: [C; 4],
) -> Condition {
    match kind {
        ScopeKind::Space => Condition::all().add(space.eq(id)),
        ScopeKind::Tenant => Condition::all().add(tenant.eq(id)),
        _ => Condition::any().add(record.eq(id)).add(outermost.eq(id)),
    }
}
