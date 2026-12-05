use std::collections::BTreeMap;

use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, QueryResult, Statement, Value,
};
#[cfg(feature = "sqlite")]
use sea_orm::{RuntimeErr, SqlxSqliteError};

use crate::MigrateError;

pub(crate) type Columns = BTreeMap<String, Vec<Column>>;
pub(crate) type Guards = BTreeMap<&'static str, String>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Column {
    name: String,
    kind: String,
    nullable: String,
    default: Option<String>,
    identity: String,
    generated: String,
}

pub(crate) async fn install_guards(
    transaction: &DatabaseTransaction,
    tables: &'static [&'static str],
) -> anyhow::Result<Guards> {
    let mut guards = BTreeMap::new();
    if transaction.get_database_backend() != DbBackend::Sqlite {
        return Ok(guards);
    }
    for &table in tables {
        let name = new_guard_name(transaction).await?;
        let identifier = quoted(&name);
        let table_name = quoted(table);
        let columns = column_references(transaction, table).await?;
        // SQLite reparses these references on DROP COLUMN and removes the marker on DROP TABLE.
        let sql = format!(
            "CREATE TEMP TRIGGER {identifier} BEFORE DELETE ON main.{table_name} BEGIN SELECT {columns}; END"
        );
        query(transaction, &sql, Vec::new()).await?;
        guards.insert(table, name);
    }
    Ok(guards)
}

pub(crate) async fn remove_guards(
    transaction: &DatabaseTransaction,
    guards: &Guards,
) -> anyhow::Result<()> {
    for name in guards.values() {
        let sql = format!("DROP TRIGGER temp.{}", quoted(name));
        query(transaction, &sql, Vec::new()).await?;
    }
    Ok(())
}

pub(crate) async fn snapshot(
    transaction: &DatabaseTransaction,
    tables: &'static [&'static str],
    guards: &Guards,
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
            let name = guards
                .get(table)
                .ok_or_else(|| anyhow::anyhow!("missing migration guard for {table}"))?;
            vec![table.into(), name.clone().into()]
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
    guards: &Guards,
) -> Result<(), MigrateError> {
    let after = snapshot(transaction, tables, guards).await?;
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

pub(crate) async fn host_error(
    transaction: &DatabaseTransaction,
    error: DbErr,
    before: &Columns,
    guards: &Guards,
) -> MigrateError {
    if let Some((table, name)) = refused_column(&error, before, guards)
        && matches!(
            unambiguous_guard(transaction, &table, &name).await,
            Ok(true)
        )
    {
        return MigrateError::ChangesOssTable { table };
    }
    MigrateError::Failed(error.into())
}

const GUARD_NONCE_BYTES: i32 = 16;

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
fn refused_column(error: &DbErr, before: &Columns, guards: &Guards) -> Option<(String, String)> {
    let DbErr::Exec(RuntimeErr::SqlxError(error)) = error else {
        return None;
    };
    let error = error.as_database_error()?;
    error.try_downcast_ref::<SqlxSqliteError>()?;
    if error.code().as_deref() != Some(SQLITE_ERROR_CODE) {
        return None;
    }
    before.iter().find_map(|(table, columns)| {
        let name = guards.get(table.as_str())?;
        let prefix = format!("error in trigger {name} after drop column: no such column: old.");
        columns
            .iter()
            .any(|column| error.message() == format!("{prefix}{}", column.name))
            .then(|| (table.clone(), name.clone()))
    })
}

#[cfg(not(feature = "sqlite"))]
fn refused_column(_error: &DbErr, _before: &Columns, _guards: &Guards) -> Option<(String, String)> {
    None
}

async fn new_guard_name(transaction: &DatabaseTransaction) -> anyhow::Result<String> {
    let row = transaction
        .query_one(
            Query::select().expr(
                Func::cust(Alias::new("hex"))
                    .arg(Func::cust(Alias::new("randomblob")).arg(GUARD_NONCE_BYTES)),
            ),
        )
        .await?
        .ok_or_else(|| anyhow::anyhow!("could not generate migration guard identity"))?;
    let nonce: String = row.try_get_by_index(0)?;
    Ok(format!("lorebay_protect_{}", nonce.to_ascii_lowercase()))
}

async fn unambiguous_guard(
    transaction: &DatabaseTransaction,
    table: &str,
    name: &str,
) -> anyhow::Result<bool> {
    let schemas = query(
        transaction,
        "SELECT name FROM pragma_database_list",
        Vec::new(),
    )
    .await?;
    let mut installed = false;
    // SQLite's ALTER error omits the schema; any other same-named trigger makes it ambiguous.
    for row in schemas {
        let schema: String = row.try_get_by_index(0)?;
        let sql = format!(
            "SELECT tbl_name FROM {}.sqlite_schema WHERE type = 'trigger' AND name = ?1",
            quoted(&schema)
        );
        let triggers = query(transaction, &sql, vec![name.into()]).await?;
        if schema == "temp" {
            installed = triggers.len() == 1 && triggers[0].try_get_by_index::<String>(0)? == table;
        } else if !triggers.is_empty() {
            return Ok(false);
        }
    }
    Ok(installed)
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
