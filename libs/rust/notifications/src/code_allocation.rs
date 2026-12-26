use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use sea_orm::sea_query::{Expr, OnConflict, Query};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, QueryTrait, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::EmailSettings;
use crate::codes::{CODE_ALPHABET, CODE_PREFIX};
use crate::entity::{notification_code as code, notification_code_length as counter};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CodeRequest {
    pub(crate) account_id: Uuid,
    pub(crate) notification_id: Uuid,
    pub(crate) occurred_at: DateTime<Utc>,
}

/// Locks the notification accounts before touching codes, updates or relay items.
pub(crate) async fn lock_code_accounts(
    transaction: &DatabaseTransaction,
    accounts: &BTreeSet<Uuid>,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    let accounts: Vec<_> = accounts.iter().copied().collect();
    for batch in accounts.chunks(QUERY_BATCH) {
        let rows = batch.iter().map(|&account_id| counter::ActiveModel {
            account_id: Set(account_id),
            length: Set(MIN_LENGTH),
            held: Set(0),
            updated_at: Set(now.fixed_offset()),
        });
        // The conflict action locks existing rows even when its WHERE prevents an update.
        // Acquiring those locks in the same pass as provisioning fixes the order for missing rows too.
        let lock = OnConflict::column(counter::Column::AccountId)
            .update_column(counter::Column::AccountId)
            .action_and_where(Expr::val(false))
            .to_owned();
        counter::Entity::insert_many(rows)
            .on_conflict(lock)
            .exec_without_returning(transaction)
            .await?;
    }
    Ok(())
}

/// Takes the locks `lock_code_accounts` takes, in the same order, on the accounts that already have a counter.
pub(crate) async fn lock_counted_accounts(
    transaction: &DatabaseTransaction,
    accounts: &BTreeSet<Uuid>,
) -> Result<(), DbErr> {
    if transaction.get_database_backend() != DbBackend::Postgres {
        return Ok(());
    }
    let accounts: Vec<_> = accounts.iter().copied().collect();
    for batch in accounts.chunks(QUERY_BATCH) {
        // A plain row lock: provisioning would leave, or bring back, a deleted account's counter.
        counter::Entity::find()
            .select_only()
            .column(counter::Column::AccountId)
            .filter(counter::Column::AccountId.is_in(batch.iter().copied()))
            .order_by_asc(counter::Column::AccountId)
            .lock_exclusive()
            .into_tuple::<Uuid>()
            .all(transaction)
            .await?;
    }
    Ok(())
}

/// Finds or assigns codes by logical update ID under the prefix's account locks.
pub(crate) async fn assign_codes(
    transaction: &DatabaseTransaction,
    requests: &[CodeRequest],
    emails: &EmailSettings,
    (now, rest): (DateTime<Utc>, Duration),
) -> Result<HashMap<Uuid, String>, DbErr> {
    let mut assigned = reserved_codes(transaction, requests.iter()).await?;
    let mut seen = HashSet::new();
    let mut pending = BTreeMap::<_, Vec<_>>::new();
    for request in requests {
        if !assigned.contains_key(&request.notification_id) && seen.insert(request.notification_id)
        {
            pending
                .entry(request.account_id)
                .or_default()
                .push(PendingCode::builder().request(request).build());
        }
    }

    let rest = TimeDelta::from_std(rest).map_err(|error| DbErr::Custom(error.to_string()))?;
    let mut accounts = load_accounts(transaction, pending).await?;
    for batch in accounts.chunks_mut(QUERY_BATCH) {
        assign_pending(transaction, batch, emails, (&mut assigned, rest)).await?;
        save_counters(transaction, batch, now).await?;
    }
    Ok(assigned)
}

pub(crate) async fn reserved_codes<'a>(
    transaction: &DatabaseTransaction,
    requests: impl Iterator<Item = &'a CodeRequest>,
) -> Result<HashMap<Uuid, String>, DbErr> {
    let mut by_id = BTreeMap::new();
    for request in requests {
        if let Some(account) = by_id.insert(request.notification_id, request.account_id)
            && account != request.account_id
        {
            return Err(account_mismatch());
        }
    }
    let ids: Vec<_> = by_id.keys().copied().collect();
    let mut assigned = HashMap::with_capacity(by_id.len());
    for batch in ids.chunks(LOOKUP_BATCH) {
        let mut query = code::Entity::find()
            .select_only()
            .columns([
                code::Column::NotificationId,
                code::Column::AccountId,
                code::Column::Code,
            ])
            .filter(code::Column::NotificationId.is_in(batch.iter().copied()))
            .order_by_asc(code::Column::AccountId)
            .order_by_asc(code::Column::Code);
        if transaction.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        for (id, account, code) in query
            .into_tuple::<(Uuid, Uuid, String)>()
            .all(transaction)
            .await?
        {
            if by_id[&id] != account {
                return Err(account_mismatch());
            }
            assigned.insert(id, code);
        }
    }
    Ok(assigned)
}

// Stored format: the column's CHECK and every code already sent fix both lengths.
const MIN_LENGTH: i16 = 4;
const MAX_LENGTH: i16 = 8;
// With four binds per inserted row, batches stay below 999 SQL parameters.
const QUERY_BATCH: usize = 200;
// Lookups bind only the update ID and fit the entire normal prefix in one query.
const LOOKUP_BATCH: usize = 900;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AccountCodes<'a> {
    counter: counter::Model,
    pending: Vec<PendingCode<'a>>,
    #[builder(default = false)]
    recounted: bool,
    #[builder(default = false)]
    changed: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PendingCode<'a> {
    request: &'a CodeRequest,
    #[builder(default = 0)]
    draws: u8,
}

impl AccountCodes<'_> {
    fn slots(&self, crowding: i64) -> Result<usize, DbErr> {
        let capacity = u32::try_from(self.counter.length)
            .ok()
            .and_then(|length| (CODE_ALPHABET.len() as i64).checked_pow(length))
            .ok_or_else(|| DbErr::Custom("invalid update code length".into()))?;
        let remaining = (capacity / crowding - i64::from(self.counter.held)).max(0);
        usize::try_from(remaining).map_err(|error| DbErr::Custom(error.to_string()))
    }

    fn grow(&mut self) -> Result<(), DbErr> {
        if self.counter.length == MAX_LENGTH {
            return Err(DbErr::Custom("update code length exhausted".into()));
        }
        self.counter.length += 1;
        for pending in &mut self.pending {
            pending.draws = 0;
        }
        self.changed = true;
        Ok(())
    }

    fn settle(
        &mut self,
        inserted: &HashSet<Uuid>,
        assigned: &HashMap<Uuid, String>,
        tries: u8,
    ) -> Result<(), DbErr> {
        self.pending.retain(|pending| {
            let id = pending.request.notification_id;
            if inserted.contains(&id) {
                self.counter.held += 1;
                self.changed = true;
            }
            !assigned.contains_key(&id)
        });
        if self.pending.iter().any(|pending| pending.draws >= tries) {
            self.grow()?;
        }
        Ok(())
    }
}

async fn load_accounts<'a>(
    transaction: &DatabaseTransaction,
    mut pending: BTreeMap<Uuid, Vec<PendingCode<'a>>>,
) -> Result<Vec<AccountCodes<'a>>, DbErr> {
    let accounts: Vec<_> = pending.keys().copied().collect();
    let mut loaded = Vec::with_capacity(accounts.len());
    for batch in accounts.chunks(QUERY_BATCH) {
        let mut query = counter::Entity::find()
            .filter(counter::Column::AccountId.is_in(batch.iter().copied()))
            .order_by_asc(counter::Column::AccountId);
        if transaction.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        for row in query.all(transaction).await? {
            if let Some(requests) = pending.remove(&row.account_id) {
                loaded.push(
                    AccountCodes::builder()
                        .counter(row)
                        .pending(requests)
                        .build(),
                );
            }
        }
    }
    if !pending.is_empty() {
        return Err(DbErr::RecordNotFound("update code account counter".into()));
    }
    Ok(loaded)
}

async fn assign_pending(
    transaction: &DatabaseTransaction,
    accounts: &mut [AccountCodes<'_>],
    emails: &EmailSettings,
    (assigned, rest): (&mut HashMap<Uuid, String>, TimeDelta),
) -> Result<(), DbErr> {
    let mut active: Vec<_> = accounts.iter_mut().collect();
    while !active.is_empty() {
        recount_crowded(transaction, &mut active, emails.code_crowding).await?;
        let mut draws = Vec::new();
        for account in &mut active {
            let slots = account.slots(emails.code_crowding)?;
            // Even if all draws succeed, the next length starts at the same crowding boundary.
            for pending in account.pending.iter_mut().take(slots) {
                draws.push((pending.request, draw_code(account.counter.length)?));
                pending.draws += 1;
            }
        }
        draws.sort_by(|(left, left_code), (right, right_code)| {
            (left.account_id, left_code).cmp(&(right.account_id, right_code))
        });
        let mut inserted = HashSet::new();
        for batch in draws.chunks(QUERY_BATCH) {
            inserted.extend(insert_draws(transaction, batch, rest).await?);
        }
        let conflicts = draws
            .iter()
            .filter(|(request, _)| !inserted.contains(&request.notification_id))
            .map(|(request, _)| *request);
        assigned.extend(reserved_codes(transaction, conflicts).await?);
        for (request, code) in draws {
            if inserted.contains(&request.notification_id) {
                assigned.insert(request.notification_id, code);
            }
        }
        for account in &mut active {
            account.settle(&inserted, assigned, emails.code_tries)?;
        }
        active.retain(|account| !account.pending.is_empty());
    }
    Ok(())
}

async fn recount_crowded(
    transaction: &DatabaseTransaction,
    accounts: &mut [&mut AccountCodes<'_>],
    crowding: i64,
) -> Result<(), DbErr> {
    let mut crowded = Vec::new();
    for account in accounts.iter() {
        if !account.recounted && account.slots(crowding)? == 0 {
            crowded.push(account.counter.account_id);
        }
    }
    if !crowded.is_empty() {
        let counts: HashMap<_, _> = code::Entity::find()
            .select_only()
            .column(code::Column::AccountId)
            .column_as(code::Column::NotificationId.count(), "held")
            .group_by(code::Column::AccountId)
            .filter(code::Column::AccountId.is_in(crowded.iter().copied()))
            .into_tuple::<(Uuid, i64)>()
            .all(transaction)
            .await?
            .into_iter()
            .collect();
        for account in accounts.iter_mut() {
            let id = account.counter.account_id;
            if crowded.binary_search(&id).is_ok() {
                let count = counts.get(&id).copied().unwrap_or_default();
                account.counter.held = i32::try_from(count)
                    .map_err(|_| DbErr::Custom("held update code count exhausted".into()))?;
                account.recounted = true;
                account.changed = true;
            }
        }
    }
    for account in accounts {
        while account.slots(crowding)? == 0 {
            account.grow()?;
        }
    }
    Ok(())
}

async fn insert_draws(
    transaction: &DatabaseTransaction,
    draws: &[(&CodeRequest, String)],
    rest: TimeDelta,
) -> Result<HashSet<Uuid>, DbErr> {
    let rows = draws
        .iter()
        .map(|(request, code)| {
            let held_until = request
                .occurred_at
                .checked_add_signed(rest)
                .ok_or_else(|| DbErr::Custom("update code hold date is out of range".into()))?;
            Ok(code::ActiveModel {
                account_id: Set(request.account_id),
                code: Set(code.clone()),
                notification_id: Set(request.notification_id),
                held_until: Set(held_until.fixed_offset()),
                ..Default::default()
            })
        })
        .collect::<Result<Vec<_>, DbErr>>()?;
    let mut insert = code::Entity::insert_many(rows)
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .into_query();
    insert.returning(Query::returning().columns([code::Column::NotificationId]));
    transaction
        .query_all(&insert)
        .await?
        .iter()
        .map(|row| row.try_get_by_index(0))
        .collect()
}

async fn save_counters(
    transaction: &DatabaseTransaction,
    accounts: &[AccountCodes<'_>],
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    let rows: Vec<_> = accounts
        .iter()
        .filter(|account| account.changed)
        .map(|account| counter::ActiveModel {
            account_id: Set(account.counter.account_id),
            length: Set(account.counter.length),
            held: Set(account.counter.held),
            updated_at: Set(now.fixed_offset()),
        })
        .collect();
    if !rows.is_empty() {
        counter::Entity::insert_many(rows)
            .on_conflict(
                OnConflict::column(counter::Column::AccountId)
                    .update_columns([
                        counter::Column::Length,
                        counter::Column::Held,
                        counter::Column::UpdatedAt,
                    ])
                    .to_owned(),
            )
            .exec_without_returning(transaction)
            .await?;
    }
    Ok(())
}

fn draw_code(length: i16) -> Result<String, DbErr> {
    let mut bytes = [0; MAX_LENGTH as usize];
    let bytes = &mut bytes[..length as usize];
    getrandom::fill(bytes).map_err(|source| DbErr::TryIntoErr {
        from: "operating system randomness",
        into: "update code",
        source: Arc::new(source),
    })?;
    let mut code = String::with_capacity(CODE_PREFIX.len() + bytes.len());
    code.push_str(CODE_PREFIX);
    code.extend(
        bytes
            .iter()
            .map(|&byte| char::from(CODE_ALPHABET[usize::from(byte & 0x1f)])),
    );
    Ok(code)
}

fn account_mismatch() -> DbErr {
    DbErr::Custom("update code belongs to a different account".into())
}
