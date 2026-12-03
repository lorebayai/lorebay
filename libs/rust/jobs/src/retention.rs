use std::iter::once;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Error, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::{Backend, RetentionChild, RetentionRule, WriteError};
use sea_orm::sea_query::{
    Alias, Asterisk, Condition, Expr, ExprTrait, Func, JoinType, LockBehavior, LockType, Order,
    Query, SelectStatement,
};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, QueryResult};
use tracing::error;

use crate::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};

/// Lease shared by runners that apply the retention rules.
pub const RETENTION_LEASE: LeaseKey = LeaseKey::new(1);
/// Time between retention sweeps.
pub const RETENTION_INTERVAL: Duration = Duration::from_secs(3_600);
/// Maximum number of rows claimed in one retention transaction.
pub const RETENTION_BATCH: u64 = 1_000;

/// Deletes rows past each rule's window, children first, in batches of `RETENTION_BATCH` claimed rows.
#[derive(Clone, Debug)]
pub struct RetentionJob {
    rules: Vec<RetentionRule>,
}

impl RetentionJob {
    pub fn new(rules: Vec<RetentionRule>) -> Self {
        Self { rules }
    }
}

impl Job for RetentionJob {
    fn key(&self) -> &str {
        "retention"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(RETENTION_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let tick_context = context.clone();
            let rules: Arc<[RetentionRule]> = Arc::from(self.rules.as_slice());
            every(context, RETENTION_INTERVAL, async move || {
                let tick_context = tick_context.clone();
                let rules = rules.clone();
                sweep(&tick_context, &rules).await
            })
            .await
        })
    }
}

const SQLITE_ROWID_ALIASES: [&str; 3] = ["rowid", "_rowid_", "oid"];

async fn sweep(context: &JobContext, rules: &[RetentionRule]) -> Result<()> {
    let mut first_error = None;
    for rule in rules {
        if context.is_stopping() {
            break;
        }
        if let Err(error) = sweep_rule(context, rule).await {
            error!(table = rule.table, %error, "retention rule failed");
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

async fn sweep_rule(context: &JobContext, rule: &RetentionRule) -> Result<()> {
    let cutoff = Utc::now()
        .checked_sub_signed(TimeDelta::from_std(rule.window)?)
        .context("retention cutoff is outside the timestamp range")?;
    for target in validate_targets(context, rule, cutoff).await? {
        delete_batches(context, rule, target, cutoff).await?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum KeySource {
    Children,
    ExpiredParents,
    ParentLookup,
}

#[derive(Clone, Copy)]
struct ChildTarget<'a> {
    link: &'a RetentionChild,
    source: KeySource,
}

#[derive(Clone, Copy)]
enum Target<'a> {
    Child(ChildTarget<'a>),
    Parent,
    ParentWithExpiredKeys,
}

fn targets(rule: &RetentionRule) -> impl Iterator<Item = Target<'_>> {
    rule.children
        .iter()
        .map(|link| {
            Target::Child(ChildTarget {
                link,
                source: KeySource::ExpiredParents,
            })
        })
        .chain(once(Target::Parent))
}

async fn validate_targets<'a>(
    context: &JobContext,
    rule: &'a RetentionRule,
    cutoff: DateTime<Utc>,
) -> Result<Vec<Target<'a>>> {
    let database = context.database();
    let backend = database.backend();
    let mut verified = Vec::new();
    for mut target in targets(rule) {
        if context.is_stopping() {
            break;
        }
        if backend == Backend::Sqlite
            && let Target::Child(child) = &mut target
        {
            child.source = sqlite_key_source(context, rule, child.link, cutoff).await?;
        }
        let validation = database.write(async |transaction| {
            let mut claim = prepare_claim(transaction, backend, rule, target, cutoff).await?;
            // Preparing a zero-row claim checks all referenced columns without claiming any rows.
            transaction.query_all(claim.rows.limit(0)).await?;
            Ok::<(), DbErr>(())
        });
        context.step(validation).await.map_err(batch_error)?;
        verified.push(target);
    }
    Ok(verified)
}

async fn child_candidates<'a>(
    transaction: &DatabaseTransaction,
    backend: Backend,
    rule: &RetentionRule,
    target: ChildTarget<'a>,
    cutoff: DateTime<Utc>,
) -> Result<(SelectStatement, Option<Target<'a>>), DbErr> {
    let child = target.link;
    let table = Alias::new(child.table);
    let foreign_key = column(&table, child.foreign_key);
    let parent = Alias::new(if child.table.eq_ignore_ascii_case("retention_parent") {
        "retention_parent_source"
    } else {
        "retention_parent"
    });
    let parent_key = column(&parent, child.parent_key);
    let mut expired_parents = Query::select();
    expired_parents
        .and_where(column(&parent, rule.age_column).lt(cutoff))
        .from_as(Alias::new(rule.table), parent.clone());
    let filter = if backend == Backend::Postgres {
        foreign_key.in_subquery(expired_parents.expr(parent_key).take())
    } else if !matches!(target.source, KeySource::ParentLookup)
        && sqlite_matching_affinity(transaction, rule, child).await?
    {
        if let KeySource::Children = target.source {
            let keys = Alias::new("referenced_keys");
            let child_keys = Query::select()
                .distinct()
                .expr_as(binary_key(foreign_key.clone()), Alias::new("value"))
                .from(table.clone())
                .take();
            expired_parents.join_subquery(
                JoinType::InnerJoin,
                child_keys,
                keys.clone(),
                parent_key.clone().eq(column(&keys, "value")),
            );
        }
        // Deduplicate under the parent column's collation before joining any children.
        expired_parents.distinct().expr(parent_key.clone());
        let rows = Query::select()
            .from_subquery(expired_parents, parent)
            .inner_join(table, parent_key.eq(foreign_key))
            .take();
        return Ok((
            rows,
            Some(Target::Child(ChildTarget {
                link: child,
                source: KeySource::ParentLookup,
            })),
        ));
    } else {
        // SQLite foreign keys compare using the parent key's collation and affinity.
        let value_without_affinity = Func::coalesce([foreign_key.clone(), foreign_key]);
        expired_parents
            .expr(Expr::val(1))
            .and_where(parent_key.eq(value_without_affinity));
        Expr::exists(expired_parents)
    };
    Ok((Query::select().from(table).and_where(filter).take(), None))
}

async fn sqlite_key_source(
    context: &JobContext,
    rule: &RetentionRule,
    child: &RetentionChild,
    cutoff: DateTime<Utc>,
) -> Result<KeySource> {
    let count_inputs = context.database().write(async |transaction| {
        // SQLite counts an unfiltered table directly from its B-tree.
        let count = Query::select()
            .expr(Func::count(Expr::col(Asterisk)))
            .from(Alias::new(child.table))
            .take();
        let children: i64 = transaction
            .query_one(&count)
            .await?
            .ok_or_else(|| DbErr::Custom("retention requires a child count".into()))?
            .try_get_by_index(0)?;
        let children = u64::try_from(children).map_err(|error| DbErr::Custom(error.to_string()))?;
        if children <= RETENTION_BATCH {
            return Ok(KeySource::Children);
        }
        let parent = Alias::new(rule.table);
        let more_parents = Query::select()
            .expr(Expr::val(1))
            .and_where(column(&parent, rule.age_column).lt(cutoff))
            .from(parent)
            .limit(1)
            .offset(children)
            .take();
        Ok(if transaction.query_one(&more_parents).await?.is_some() {
            KeySource::Children
        } else {
            KeySource::ExpiredParents
        })
    });
    match context.step(count_inputs).await {
        Ok(source) => Ok(source),
        // The size comparison is advisory; a large input still gets a bounded delete.
        Err(WriteError::Timeout) => Ok(KeySource::ExpiredParents),
        Err(error) => Err(batch_error(error)),
    }
}

async fn delete_batches(
    context: &JobContext,
    rule: &RetentionRule,
    mut target: Target<'_>,
    cutoff: DateTime<Utc>,
) -> Result<()> {
    let database = context.database();
    let backend = database.backend();
    while !context.is_stopping() {
        let mut retry = None;
        let batch = database.write(async |transaction| {
            let claim = prepare_claim(transaction, backend, rule, target, cutoff).await?;
            let delete = Query::delete()
                .from_table(claim.table)
                .and_where(claim.handle.in_subquery(claim.rows))
                .to_owned();
            // Only a timed-out DELETE can choose another plan for its rolled-back claim.
            retry = claim.on_timeout;
            let deleted = transaction.execute(&delete).await?.rows_affected();
            retry = None;
            Ok(deleted)
        });
        match (context.step(batch).await, retry) {
            (Ok(deleted), _) if deleted < RETENTION_BATCH => break,
            (Ok(_), _) => {}
            (Err(WriteError::Timeout), Some(alternate)) => target = alternate,
            (Err(error), _) => return Err(batch_error(error)),
        }
    }
    Ok(())
}

fn batch_error(error: WriteError<DbErr>) -> Error {
    match error {
        WriteError::Operation(error) => Error::from(error),
        other => other.into(),
    }
}

struct Claim<'a> {
    table: Alias,
    rows: SelectStatement,
    handle: Expr,
    on_timeout: Option<Target<'a>>,
}

async fn prepare_claim<'a>(
    transaction: &DatabaseTransaction,
    backend: Backend,
    rule: &RetentionRule,
    target: Target<'a>,
    cutoff: DateTime<Utc>,
) -> Result<Claim<'a>, DbErr> {
    let (table, mut claim, on_timeout) = match target {
        Target::Child(child) => {
            let (rows, retry) = child_candidates(transaction, backend, rule, child, cutoff).await?;
            (Alias::new(child.link.table), rows, retry)
        }
        Target::Parent | Target::ParentWithExpiredKeys => {
            let table = Alias::new(rule.table);
            let rows = Query::select()
                .from(table.clone())
                .and_where(column(&table, rule.age_column).lt(cutoff))
                .take();
            let retry = (backend == Backend::Sqlite
                && matches!(target, Target::Parent)
                && !rule.children.is_empty())
            .then_some(Target::ParentWithExpiredKeys);
            (table, rows, retry)
        }
    };
    let identity = match backend {
        // Tuple locations can repeat across physical partitions of one table.
        Backend::Postgres => vec![column(&table, "tableoid"), column(&table, "ctid")],
        Backend::Sqlite => sqlite_identity(transaction, &table, &claim).await?,
    };
    if !matches!(target, Target::Child(_)) {
        let expired_only = matches!(target, Target::ParentWithExpiredKeys).then_some(cutoff);
        for link in rule.children {
            claim.and_where(
                no_remaining_children(transaction, backend, rule, link, expired_only).await?,
            );
        }
    }
    claim.exprs(identity.iter().cloned()).limit(RETENTION_BATCH);
    if backend == Backend::Postgres {
        claim.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    }
    Ok(Claim {
        table,
        rows: claim,
        handle: row_handle(identity),
        on_timeout,
    })
}

async fn no_remaining_children(
    transaction: &DatabaseTransaction,
    backend: Backend,
    rule: &RetentionRule,
    child: &RetentionChild,
    expired_only: Option<DateTime<Utc>>,
) -> Result<Expr, DbErr> {
    let parent = Alias::new(rule.table);
    let source = Alias::new(if rule.table.eq_ignore_ascii_case("retention_child") {
        "retention_child_source"
    } else {
        "retention_child"
    });
    let parent_key = column(&parent, child.parent_key);
    let foreign_key = column(&source, child.foreign_key);
    let mut references = Query::select();
    references.from_as(Alias::new(child.table), source);
    if backend == Backend::Sqlite {
        // A noncolumn expression leaves both affinity and collation to the parent key.
        let untyped_key = Func::coalesce([foreign_key.clone(), foreign_key.clone()]);
        if let Some(cutoff) = expired_only {
            // Only child values matching an expired key need space in the membership set.
            let expired = Query::select()
                .expr(parent_key.clone())
                .and_where(column(&parent, rule.age_column).lt(cutoff))
                .from(parent)
                .take();
            references.and_where(Expr::from(untyped_key.clone()).in_subquery(expired));
        }
        let value = if sqlite_matching_affinity(transaction, rule, child).await? {
            foreign_key
        } else {
            untyped_key.into()
        };
        // A NULL on either side cannot identify a child of this parent.
        return Ok(parent_key
            .in_subquery(references.expr(value).take())
            .is_not(true));
    }
    references
        .expr(Expr::val(1))
        .and_where(parent_key.eq(foreign_key));
    Ok(Expr::not_exists(references))
}

fn row_handle(identity: Vec<Expr>) -> Expr {
    match identity.as_slice() {
        [handle] => handle.clone(),
        _ => Expr::tuple(identity),
    }
}

fn column(table: &Alias, name: &str) -> Expr {
    // SQLite can interpret an unqualified unknown identifier as text.
    Expr::col((table.clone(), Alias::new(name)))
}

async fn sqlite_identity(
    transaction: &DatabaseTransaction,
    table: &Alias,
    candidates: &SelectStatement,
) -> Result<Vec<Expr>, DbErr> {
    let target = sqlite_target(transaction, table).await?;
    let schema: String = target.try_get("", "schema")?;
    let kind: String = target.try_get("", "type")?;
    let without_rowid = target.try_get::<i64>("", "wr")? != 0;
    if !matches!(kind.as_str(), "table" | "shadow" | "virtual") {
        return Err(missing_identity(table));
    }

    let rows = sqlite_columns(transaction, table, schema).await?;
    let names = rows
        .iter()
        .map(|row| row.try_get::<String>("", "name"))
        .collect::<Result<Vec<_>, _>>()?;
    if names.is_empty() {
        return Err(missing_identity(table));
    }
    if !without_rowid
        && let Some(alias) = SQLITE_ROWID_ALIASES
            .into_iter()
            .find(|alias| names.iter().all(|name| !name.eq_ignore_ascii_case(alias)))
    {
        return Ok(vec![column(table, alias)]);
    }
    sqlite_primary_key(transaction, table, candidates, rows.iter().zip(names)).await
}

async fn sqlite_columns(
    transaction: &DatabaseTransaction,
    table: &Alias,
    schema: String,
) -> Result<Vec<QueryResult>, DbErr> {
    let query = Query::select()
        .columns(["name", "type", "notnull", "pk"].map(Alias::new))
        .from_function(
            Func::cust(Alias::new("pragma_table_xinfo"))
                .arg(table.0.as_str())
                .arg(schema),
            Alias::new("columns"),
        )
        .order_by(Alias::new("pk"), Order::Asc)
        .to_owned();
    transaction.query_all(&query).await
}

async fn sqlite_affinity(
    transaction: &DatabaseTransaction,
    table: &str,
    key: &str,
) -> Result<Option<SqliteAffinity>, DbErr> {
    let table = Alias::new(table);
    let target = sqlite_target(transaction, &table).await?;
    let kind: String = target.try_get("", "type")?;
    if !matches!(kind.as_str(), "table" | "shadow") {
        return Ok(None);
    }
    let strict = target.try_get::<i64>("", "strict")? != 0;
    let columns = sqlite_columns(transaction, &table, target.try_get("", "schema")?).await?;
    for column in columns {
        if column
            .try_get::<String>("", "name")?
            .eq_ignore_ascii_case(key)
        {
            let declared: String = column.try_get("", "type")?;
            return Ok(Some(declared_affinity(&declared, strict)));
        }
    }
    // An unshadowed rowid alias is an integer key even though table_xinfo omits it.
    if target.try_get::<i64>("", "wr")? == 0
        && SQLITE_ROWID_ALIASES
            .iter()
            .any(|alias| key.eq_ignore_ascii_case(alias))
    {
        return Ok(Some(SqliteAffinity::Integer));
    }
    Ok(None)
}

async fn sqlite_matching_affinity(
    transaction: &DatabaseTransaction,
    rule: &RetentionRule,
    child: &RetentionChild,
) -> Result<bool, DbErr> {
    let parent = sqlite_affinity(transaction, rule.table, child.parent_key).await?;
    let child = sqlite_affinity(transaction, child.table, child.foreign_key).await?;
    Ok(parent.is_some() && parent == child)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SqliteAffinity {
    Blob,
    Integer,
    Numeric,
    Real,
    Text,
}

fn declared_affinity(declared: &str, strict: bool) -> SqliteAffinity {
    let declared = declared.to_ascii_uppercase();
    match declared.as_str() {
        "ANY" if strict => SqliteAffinity::Blob,
        name if name.contains("INT") => SqliteAffinity::Integer,
        name if name.contains("CHAR") || name.contains("CLOB") || name.contains("TEXT") => {
            SqliteAffinity::Text
        }
        name if name.is_empty() || name.contains("BLOB") => SqliteAffinity::Blob,
        name if name.contains("REAL") || name.contains("FLOA") || name.contains("DOUB") => {
            SqliteAffinity::Real
        }
        _ => SqliteAffinity::Numeric,
    }
}

async fn sqlite_target(
    transaction: &DatabaseTransaction,
    table: &Alias,
) -> Result<QueryResult, DbErr> {
    let tables = Alias::new("tables");
    let databases = Alias::new("databases");
    let schema = column(&tables, "schema");
    // Unqualified names resolve against temp, main, then attached databases in attachment order.
    let search_order = Expr::case(schema.clone().eq("temp"), -1).finally(column(&databases, "seq"));
    let query = Query::select()
        .exprs([
            schema.clone(),
            column(&tables, "type"),
            column(&tables, "wr"),
            column(&tables, "strict"),
        ])
        .from_function(
            Func::cust(Alias::new("pragma_table_list")).arg(table.0.as_str()),
            tables,
        )
        .from_function(
            Func::cust(Alias::new("pragma_database_list")),
            databases.clone(),
        )
        .and_where(schema.eq(column(&databases, "name")))
        .order_by_expr(search_order.into(), Order::Asc)
        .limit(1)
        .to_owned();
    transaction
        .query_one(&query)
        .await?
        .ok_or_else(|| missing_identity(table))
}

async fn sqlite_primary_key(
    transaction: &DatabaseTransaction,
    table: &Alias,
    candidates: &SelectStatement,
    columns: impl IntoIterator<Item = (&QueryResult, String)>,
) -> Result<Vec<Expr>, DbErr> {
    let mut keys = Vec::new();
    let mut missing = Condition::any();
    for (metadata, name) in columns {
        if metadata.try_get::<i64>("", "pk")? > 0 {
            let key = column(table, &name);
            if metadata.try_get::<i64>("", "notnull")? == 0 {
                missing = missing.add(key.clone().is_null());
            }
            keys.push(binary_key(key));
        }
    }
    if keys.is_empty() {
        return Err(missing_identity(table));
    }
    if !missing.is_empty() {
        let query = candidates
            .clone()
            .expr(Expr::val(1))
            .cond_where(missing)
            .limit(1)
            .to_owned();
        if transaction.query_one(&query).await?.is_some() {
            return Err(missing_identity(table));
        }
    }
    Ok(keys)
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no builder for the COLLATE operator"
)]
fn binary_key(key: Expr) -> Expr {
    // A column's default collation can equate strings distinguished by its key or its parent link.
    Expr::cust_with_expr("? COLLATE BINARY", key)
}

fn missing_identity(table: &Alias) -> DbErr {
    DbErr::Custom(format!(
        "retention cannot identify rows uniquely in {}",
        table.0
    ))
}
