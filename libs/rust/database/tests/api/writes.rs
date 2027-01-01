use std::time::Duration;

use lorebay_database::{WriteError, is_database_timeout};
use opentelemetry::global;
use opentelemetry_sdk::metrics::data::{
    AggregatedMetrics, MetricData, ResourceMetrics, SumDataPoint,
};
use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};
#[cfg(feature = "sqlite")]
use sea_orm::Statement;
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    ActiveValue::Set, ConnectionTrait, DatabaseConnection, DbErr, EntityTrait,
    SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use thiserror::Error;
use tokio::time::timeout;
use uuid::Uuid;

use crate::helpers::{Backend, TestDatabase, child, parent, test_database};

#[tokio::test]
async fn write_past_bound_answers_timeout() {
    let test = test_database().await;
    let result = match test.database.backend() {
        Backend::Postgres => {
            test.database
                .write(async |transaction| {
                    transaction
                        .query_one(
                            &Query::select()
                                .expr(Func::cust(Alias::new("pg_sleep")).arg(1.5))
                                .to_owned(),
                        )
                        .await?;
                    Ok::<_, QueryError>(())
                })
                .await
        }
        Backend::Sqlite => {
            let lock = test
                .admin
                .begin_with_options(TransactionOptions {
                    sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                    ..Default::default()
                })
                .await
                .expect("a second writer needs an existing write lock");
            let mut work_started = false;
            let write = test.database.write(async |transaction| {
                work_started = true;
                parent::Entity::insert(parent::ActiveModel {
                    id: Set(Uuid::now_v7()),
                })
                .exec(transaction)
                .await?;
                Ok::<_, QueryError>(())
            });
            // SQLite's own busy wait is 5s, so only the configured 1s bound answers in time.
            let result = timeout(Duration::from_secs(4), write)
                .await
                .expect("the write answers while the lock is held");
            lock.rollback()
                .await
                .expect("the first writer can release the lock");
            assert!(
                !work_started,
                "SQLite claims the write lock before invoking work"
            );
            result
        }
    };
    assert!(
        is_database_timeout(result.as_ref().unwrap_err()),
        "bounded-write timeouts remain recognizable through their sources"
    );
    assert!(
        matches!(result, Err(WriteError::Timeout(_))),
        "callers can retry a database timeout"
    );
}

#[tokio::test]
async fn write_refuses_row_naming_missing_parent() {
    let test = test_database().await;
    let id = Uuid::now_v7();

    let result = test
        .database
        .write(async |transaction| {
            child::Entity::insert(child::ActiveModel {
                id: Set(id),
                parent_id: Set(Uuid::now_v7()),
            })
            .exec(transaction)
            .await
        })
        .await;

    assert!(
        matches!(result, Err(WriteError::Operation(_))),
        "the foreign key is checked while inserting the child, before commit"
    );
    if let Err(WriteError::Operation(error)) = &result {
        assert!(
            !is_database_timeout(error),
            "constraint failures retain their non-timeout classification"
        );
    }
    let child = child::Entity::find_by_id(id)
        .one(test.database.connection())
        .await
        .expect("reads remain available after the failed write");
    assert!(child.is_none(), "a child needs an existing parent");
}

#[derive(Debug, Error)]
#[error("the operation could not run its query")]
struct QueryError(#[from] DbErr);

#[derive(Debug, Error)]
#[error("the domain refused the operation")]
struct DomainRefusal;

#[tokio::test]
async fn write_records_other_error_when_closure_hits_database_failure() {
    let exporter = InMemoryMetricExporter::default();
    let provider = SdkMeterProvider::builder()
        .with_reader(PeriodicReader::builder(exporter.clone()).build())
        .build();
    global::set_meter_provider(provider.clone());
    let test = test_database().await;

    assert_excluded_closure_errors(&test).await;

    provider.force_flush().expect("metric flush succeeds");
    assert_eq!(
        other_error_count(&exporter.get_finished_metrics().expect("metrics export")),
        0,
        "domain refusals, constraints, and logical SeaORM errors are excluded"
    );

    let result = test
        .database
        .write(async |transaction| {
            transaction
                .query_one(
                    &Query::select()
                        .column(Alias::new("id"))
                        .from(Alias::new("missing_table"))
                        .to_owned(),
                )
                .await
                .map_err(QueryError)
        })
        .await;
    assert!(matches!(result, Err(WriteError::Operation(_))));

    provider.force_flush().expect("metric flush succeeds");
    assert_eq!(
        other_error_count(&exporter.get_finished_metrics().expect("metrics export")),
        1,
        "non-constraint database failures inside write closures record kind=other"
    );
    provider.shutdown().expect("meter provider shuts down");
}

async fn assert_excluded_closure_errors(test: &TestDatabase) {
    assert!(matches!(
        test.database
            .write(async |_| Err::<(), _>(DomainRefusal))
            .await,
        Err(WriteError::Operation(DomainRefusal))
    ));
    assert!(matches!(
        test.database
            .write(async |transaction| {
                child::Entity::insert(child::ActiveModel {
                    id: Set(Uuid::now_v7()),
                    parent_id: Set(Uuid::now_v7()),
                })
                .exec(transaction)
                .await
            })
            .await,
        Err(WriteError::Operation(_))
    ));
    assert!(matches!(
        test.database
            .write(async |_| Err::<(), _>(DbErr::RecordNotUpdated))
            .await,
        Err(WriteError::Operation(DbErr::RecordNotUpdated))
    ));
    #[cfg(feature = "sqlite")]
    if test.database.backend() == Backend::Sqlite {
        create_sqlite_abort_trigger(&test.admin).await;
        assert!(matches!(
            test.database
                .write(async |transaction| {
                    parent::Entity::insert(parent::ActiveModel {
                        id: Set(Uuid::now_v7()),
                    })
                    .exec(transaction)
                    .await
                })
                .await,
            Err(WriteError::Operation(_))
        ));
    }
}

#[cfg(feature = "sqlite")]
#[expect(
    clippy::disallowed_methods,
    reason = "sea-query cannot express a SQLite trigger with RAISE(ABORT)"
)]
async fn create_sqlite_abort_trigger(admin: &DatabaseConnection) {
    let created = admin
        .execute_raw(Statement::from_string(
            admin.get_database_backend(),
            "CREATE TRIGGER refuse_parent BEFORE INSERT ON parent \
             BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        ))
        .await;
    assert!(created.is_ok(), "SQLite trigger setup succeeds");
}

fn other_error_count(batches: &[ResourceMetrics]) -> u64 {
    batches
        .iter()
        .flat_map(ResourceMetrics::scope_metrics)
        .flat_map(|scope| scope.metrics())
        .filter(|metric| metric.name() == "lorebay.db.write.errors")
        .filter_map(|metric| match metric.data() {
            AggregatedMetrics::U64(MetricData::Sum(sum)) => Some(sum.data_points()),
            _ => None,
        })
        .flatten()
        .filter(|point| {
            point
                .attributes()
                .any(|kv| kv.key.as_str() == "kind" && kv.value.as_str() == "other")
        })
        .map(SumDataPoint::value)
        .max()
        .unwrap_or(0)
}
