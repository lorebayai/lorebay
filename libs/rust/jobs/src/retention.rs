use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Error, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::{Backend, RetentionChild, RetentionRule, WriteError};
use sea_orm::sea_query::{
    Alias, Condition, Expr, ExprTrait, Func, LockBehavior, LockType, Order, Query,
};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, QueryResult};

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

async fn sweep(context: &JobContext, rules: &[RetentionRule]) -> Result<()> {
    let backend = context.database().backend();
    for rule in rules {
        if context.is_stopping() {
            break;
        }
        let cutoff = Utc::now()
            .checked_sub_signed(TimeDelta::from_std(rule.window)?)
            .context("retention cutoff is outside the timestamp range")?;
        for child in rule.children {
            let (table, filter) = child_target(backend, rule, child, cutoff);
            delete_batches(context, &table, &filter).await?;
        }
        let parent_table = Alias::new(rule.table);
        let expired = column(&parent_table, rule.age_column).lt(cutoff);
        delete_batches(context, &parent_table, &expired).await?;
    }
    Ok(())
}

fn child_target(
    backend: Backend,
    rule: &RetentionRule,
    child: &RetentionChild,
    cutoff: DateTime<Utc>,
) -> (Alias, Expr) {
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
        .from_as(Alias::new(rule.table), parent);
    let filter = match backend {
        Backend::Postgres => foreign_key.in_subquery(expired_parents.expr(parent_key).take()),
        Backend::Sqlite => {
            // SQLite foreign keys compare using the parent key's collation and affinity.
            let value_without_affinity = Func::coalesce([foreign_key.clone(), foreign_key]);
            expired_parents
                .expr(Expr::val(1))
                .and_where(parent_key.eq(value_without_affinity));
            Expr::exists(expired_parents)
        }
    };
    (table, filter)
}

async fn delete_batches(context: &JobContext, table: &Alias, filter: &Expr) -> Result<()> {
    let database = context.database();
    let backend = database.backend();
    while !context.is_stopping() {
        let batch = database
            .write(async |transaction| delete_batch(transaction, backend, table, filter).await);
        let deleted = context.step(batch).await.map_err(|error| match error {
            WriteError::Operation(error) => Error::from(error),
            other => other.into(),
        })?;
        if deleted < RETENTION_BATCH {
            break;
        }
    }
    Ok(())
}

async fn delete_batch(
    transaction: &DatabaseTransaction,
    backend: Backend,
    table: &Alias,
    filter: &Expr,
) -> Result<u64, DbErr> {
    let identity = match backend {
        // Tuple locations can repeat across physical partitions of one table.
        Backend::Postgres => vec![column(table, "tableoid"), column(table, "ctid")],
        Backend::Sqlite => sqlite_identity(transaction, table, filter).await?,
    };
    let mut claim = Query::select();
    claim
        .exprs(identity.iter().cloned())
        .from(table.clone())
        .and_where(filter.clone())
        .limit(RETENTION_BATCH);
    if backend == Backend::Postgres {
        claim.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    }
    let handle = match identity.as_slice() {
        [handle] => handle.clone(),
        _ => Expr::tuple(identity),
    };
    let delete = Query::delete()
        .from_table(table.clone())
        .and_where(handle.in_subquery(claim))
        .to_owned();
    Ok(transaction.execute(&delete).await?.rows_affected())
}

fn column(table: &Alias, name: &str) -> Expr {
    // SQLite can interpret an unqualified unknown identifier as text.
    Expr::col((table.clone(), Alias::new(name)))
}

async fn sqlite_identity(
    transaction: &DatabaseTransaction,
    table: &Alias,
    filter: &Expr,
) -> Result<Vec<Expr>, DbErr> {
    let target = sqlite_target(transaction, table).await?;
    let schema: String = target.try_get("", "schema")?;
    let kind: String = target.try_get("", "type")?;
    let without_rowid = target.try_get::<i64>("", "wr")? != 0;
    if !matches!(kind.as_str(), "table" | "shadow" | "virtual") {
        return Err(missing_identity(table));
    }

    let query = Query::select()
        .columns([Alias::new("name"), Alias::new("notnull"), Alias::new("pk")])
        .from_function(
            Func::cust(Alias::new("pragma_table_xinfo"))
                .arg(table.0.as_str())
                .arg(schema),
            Alias::new("columns"),
        )
        .order_by(Alias::new("pk"), Order::Asc)
        .to_owned();
    let rows = transaction.query_all(&query).await?;
    let names = rows
        .iter()
        .map(|row| row.try_get::<String>("", "name"))
        .collect::<Result<Vec<_>, _>>()?;
    if names.is_empty() {
        return Err(missing_identity(table));
    }
    if !without_rowid
        && let Some(alias) = ["rowid", "_rowid_", "oid"]
            .into_iter()
            .find(|alias| names.iter().all(|name| !name.eq_ignore_ascii_case(alias)))
    {
        return Ok(vec![column(table, alias)]);
    }
    sqlite_primary_key(transaction, table, filter, rows.iter().zip(names)).await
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
    filter: &Expr,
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
        let query = Query::select()
            .expr(Expr::val(1))
            .from(table.clone())
            .and_where(filter.clone())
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
    // A key's index can distinguish strings that the column's default collation equates.
    Expr::cust_with_expr("? COLLATE BINARY", key)
}

fn missing_identity(table: &Alias) -> DbErr {
    DbErr::Custom(format!(
        "retention cannot identify rows uniquely in {}",
        table.0
    ))
}
