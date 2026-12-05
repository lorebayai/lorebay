use std::collections::BTreeMap;

use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, QueryResult, Statement, Value};

use typed_builder::TypedBuilder;

use crate::MigrateError;

pub(crate) type Columns = BTreeMap<String, Vec<Column>>;

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Column {
    name: String,
    kind: String,
    nullable: String,
    default: Option<String>,
}

pub(crate) async fn snapshot(
    transaction: &DatabaseTransaction,
    tables: &'static [&'static str],
) -> anyhow::Result<Columns> {
    let mut snapshot = BTreeMap::new();
    // SQLite's table-valued pragma takes one table per invocation.
    for &table in tables {
        let backend = transaction.get_database_backend();
        let sql = match backend {
            DbBackend::Postgres => {
                "SELECT column_name, concat_ws(':', udt_schema, udt_name, character_maximum_length, numeric_precision, numeric_scale, datetime_precision), is_nullable, column_default FROM information_schema.columns WHERE table_schema = current_schema() AND table_name = $1 ORDER BY column_name"
            }
            _ => {
                "SELECT name, type, CAST(\"notnull\" AS TEXT), dflt_value FROM pragma_table_info(?) ORDER BY name"
            }
        };
        let columns = query(transaction, sql, vec![table.into()])
            .await?
            .into_iter()
            .map(|row| {
                Ok(Column {
                    name: row.try_get_by_index(0)?,
                    kind: row.try_get_by_index(1)?,
                    nullable: row.try_get_by_index(2)?,
                    default: row.try_get_by_index(3)?,
                })
            })
            .collect::<Result<Vec<_>, sea_orm::DbErr>>()?;
        snapshot.insert(table.to_owned(), columns);
    }
    Ok(snapshot)
}

pub(crate) async fn check(
    transaction: &DatabaseTransaction,
    before: Columns,
    tables: &'static [&'static str],
    histories: &[String],
) -> Result<(), MigrateError> {
    let after = snapshot(transaction, tables).await?;
    for (table, columns) in before {
        if columns.is_empty() || after.get(&table) != Some(&columns) {
            return Err(MigrateError::ChangesOssTable { table });
        }
    }
    for (table, oss_table) in foreign_keys(transaction).await? {
        if !tables.contains(&table.as_str())
            && !histories.contains(&table)
            && tables.contains(&oss_table.as_str())
        {
            return Err(MigrateError::ForeignKeyIntoOssTable { table, oss_table });
        }
    }
    Ok(())
}

async fn foreign_keys(transaction: &DatabaseTransaction) -> anyhow::Result<Vec<(String, String)>> {
    let sql = match transaction.get_database_backend() {
        DbBackend::Postgres => {
            "SELECT source.relname::text, target.relname::text FROM pg_constraint c JOIN pg_class source ON source.oid = c.conrelid JOIN pg_namespace n ON n.oid = source.relnamespace JOIN pg_class target ON target.oid = c.confrelid JOIN pg_namespace target_ns ON target_ns.oid = target.relnamespace WHERE c.contype = 'f' AND n.nspname = current_schema() AND target_ns.nspname = current_schema() ORDER BY source.relname, target.relname"
        }
        _ => {
            "SELECT m.name, f.\"table\" FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f WHERE m.type = 'table' ORDER BY m.name, f.\"table\""
        }
    };
    query(transaction, sql, Vec::new())
        .await?
        .into_iter()
        .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
        .collect()
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot express table-valued SQLite pragmas or Postgres schema catalog casts and joins"
)]
async fn query(
    transaction: &DatabaseTransaction,
    sql: &str,
    values: Vec<Value>,
) -> anyhow::Result<Vec<QueryResult>> {
    Ok(transaction
        .query_all_raw(Statement::from_sql_and_values(
            transaction.get_database_backend(),
            sql,
            values,
        ))
        .await?)
}
