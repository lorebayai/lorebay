use std::collections::BTreeMap;

use sea_orm::{
    ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, QueryResult, Statement, Value,
};
#[cfg(feature = "sqlite")]
use sea_orm::{RuntimeErr, SqlxSqliteError};

use crate::MigrateError;

pub(crate) type Columns = BTreeMap<String, Vec<Column>>;

pub(crate) enum GuardAction {
    Install,
    Remove,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Column {
    name: String,
    kind: String,
    nullable: String,
    default: Option<String>,
    identity: String,
    generated: String,
}

pub(crate) async fn guard(
    transaction: &DatabaseTransaction,
    tables: &'static [&'static str],
    action: GuardAction,
) -> anyhow::Result<()> {
    if transaction.get_database_backend() != DbBackend::Sqlite {
        return Ok(());
    }
    for table in tables {
        let name = quoted(&guard_name(table));
        let table_name = quoted(table);
        // SQLite reparses these references on DROP COLUMN and removes the marker on DROP TABLE.
        let sql = match action {
            GuardAction::Install => {
                let columns = column_references(transaction, table).await?;
                format!(
                    "CREATE TEMP TRIGGER {name} BEFORE DELETE ON main.{table_name} BEGIN SELECT {columns}; END"
                )
            }
            GuardAction::Remove => format!("DROP TRIGGER temp.{name}"),
        };
        query(transaction, &sql, Vec::new()).await?;
    }
    Ok(())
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
                "SELECT column_name, concat_ws(':', udt_schema, udt_name, character_maximum_length, numeric_precision, numeric_scale, datetime_precision), is_nullable, column_default, concat_ws(':', t.oid::text, a.attnum::text), concat_ws(':', is_generated, generation_expression) FROM information_schema.columns c JOIN pg_namespace n ON n.nspname = c.table_schema JOIN pg_class t ON t.relnamespace = n.oid AND t.relname = c.table_name JOIN pg_attribute a ON a.attrelid = t.oid AND a.attname = c.column_name WHERE table_schema = current_schema() AND table_name = $1 ORDER BY column_name"
            }
            _ => {
                "SELECT name, type, CAST(\"notnull\" AS TEXT), dflt_value, (SELECT CAST(count(*) AS TEXT) FROM sqlite_temp_master WHERE type = 'trigger' AND name = ?2 AND tbl_name = ?1), CAST(hidden AS TEXT) FROM pragma_table_xinfo(?1) ORDER BY name"
            }
        };
        let values = if backend == DbBackend::Postgres {
            vec![table.into()]
        } else {
            vec![table.into(), guard_name(table).into()]
        };
        let columns = query(transaction, sql, values)
            .await?
            .into_iter()
            .map(|row| {
                Ok(Column {
                    name: row.try_get_by_index(0)?,
                    kind: row.try_get_by_index(1)?,
                    nullable: row.try_get_by_index(2)?,
                    default: row.try_get_by_index(3)?,
                    identity: row.try_get_by_index(4)?,
                    generated: row.try_get_by_index(5)?,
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
    for (table, oss_table, same_schema) in foreign_keys(transaction).await? {
        if !(same_schema && (tables.contains(&table.as_str()) || histories.contains(&table)))
            && tables.contains(&oss_table.as_str())
        {
            return Err(MigrateError::ForeignKeyIntoOssTable { table, oss_table });
        }
    }
    Ok(())
}

pub(crate) fn host_error(error: DbErr, before: &Columns) -> MigrateError {
    if let Some(table) = refused_column(&error, before) {
        return MigrateError::ChangesOssTable { table };
    }
    MigrateError::Failed(error.into())
}

#[cfg(feature = "sqlite")]
const SQLITE_ERROR_CODE: &str = "1";

async fn column_references(
    transaction: &DatabaseTransaction,
    table: &str,
) -> anyhow::Result<String> {
    query(
        transaction,
        "SELECT name FROM pragma_table_xinfo(?) ORDER BY cid",
        vec![table.into()],
    )
    .await?
    .into_iter()
    .map(|row| {
        row.try_get_by_index::<String>(0)
            .map(|name| format!("old.{}", quoted(&name)))
    })
    .collect::<Result<Vec<_>, _>>()
    .map(|columns| columns.join(", "))
    .map_err(Into::into)
}

#[cfg(feature = "sqlite")]
fn refused_column(error: &DbErr, before: &Columns) -> Option<String> {
    let DbErr::Exec(RuntimeErr::SqlxError(error)) = error else {
        return None;
    };
    let error = error.as_database_error()?;
    error.try_downcast_ref::<SqlxSqliteError>()?;
    if error.code().as_deref() != Some(SQLITE_ERROR_CODE) {
        return None;
    }
    before.iter().find_map(|(table, columns)| {
        let prefix = format!(
            "error in trigger {} after drop column: no such column: old.",
            guard_name(table)
        );
        columns
            .iter()
            .any(|column| error.message() == format!("{prefix}{}", column.name))
            .then(|| table.clone())
    })
}

#[cfg(not(feature = "sqlite"))]
fn refused_column(_error: &DbErr, _before: &Columns) -> Option<String> {
    None
}

fn guard_name(table: &str) -> String {
    format!("lorebay_protect_{table}")
}

fn quoted(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

async fn foreign_keys(
    transaction: &DatabaseTransaction,
) -> anyhow::Result<Vec<(String, String, bool)>> {
    let sql = match transaction.get_database_backend() {
        DbBackend::Postgres => {
            "SELECT CASE WHEN n.nspname = current_schema() THEN source.relname::text ELSE quote_ident(n.nspname) || '.' || quote_ident(source.relname) END, target.relname::text, n.nspname = current_schema() FROM pg_constraint c JOIN pg_class source ON source.oid = c.conrelid JOIN pg_namespace n ON n.oid = source.relnamespace JOIN pg_class target ON target.oid = c.confrelid JOIN pg_namespace target_ns ON target_ns.oid = target.relnamespace WHERE c.contype = 'f' AND target_ns.nspname = current_schema() ORDER BY source.relname, target.relname"
        }
        _ => {
            "SELECT m.name, f.\"table\", TRUE FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f WHERE m.type = 'table' ORDER BY m.name, f.\"table\""
        }
    };
    query(transaction, sql, Vec::new())
        .await?
        .into_iter()
        .map(|row| {
            Ok((
                row.try_get_by_index(0)?,
                row.try_get_by_index(1)?,
                row.try_get_by_index(2)?,
            ))
        })
        .collect()
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot express temporary SQLite triggers, table-valued pragmas or Postgres schema catalog casts and joins"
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
