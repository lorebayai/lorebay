use std::sync::mpsc;
use std::time::SystemTime;

use anyhow::Result;
use lorebay_core::{
    PersonDetails, TenantKind, add_person, people_in_tenant, remove_person, tenants_without_creator,
};
use lorebay_database::{Database, DatabaseOptions, begin_read};
use lorebay_jobs::{LeaseBackend, ProcessRole};
use lorebay_server::Server;
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Alias, Asterisk, Expr, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, FromQueryResult};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::STARTUP_TIMEOUT;
use crate::helpers::{
    Fixture, WriteBoundary, seed_library, settings_starter, sign_in, start_then_stop,
    wait_for_database_lock_waiters,
};

mod digest_defaults;

#[tokio::test]
async fn first_start_writes_server_setting_defaults() -> Result<()> {
    for roles in [
        vec![ProcessRole::Serve, ProcessRole::Work],
        vec![ProcessRole::Work],
    ] {
        let mut fixture = Fixture::new().await;
        if fixture.postgres.is_some() {
            fixture.config.jobs.leases = LeaseBackend::Postgres;
            fixture.config.live.bus = lorebay_live::LiveBusBackend::Postgres;
        } else if roles.len() == 1 {
            fixture.close().await;
            continue;
        }
        fixture.config.org.bootstrap = roles.contains(&ProcessRole::Serve);
        fixture.config.roles = roles;
        let before = DateTimeUtc::from(SystemTime::now());
        start_then_stop(fixture.config.clone()).await?;
        let database = connect(&fixture).await?;
        let row = read(&database).await?;
        assert_defaults(&row);
        assert!(row.created_at >= before && row.created_at <= DateTimeUtc::from(SystemTime::now()));
        for (column, value) in [
            ("singleton", Expr::val(false)),
            ("max_spaces", Expr::val(-1_i64)),
            ("max_agents_per_person", Expr::val(-1_i64)),
            ("max_storage", Expr::val(-1_i64)),
        ] {
            let mut change = Query::update();
            change
                .table(Alias::new("server_setting"))
                .value(Alias::new(column), value);
            let error = database
                .write(async |tx| tx.execute(&change).await)
                .await
                .unwrap_err();
            let check = format!("server_setting_{column}_check");
            assert!(format!("{error:?}").contains(&check), "{check}: {error:?}");
        }
        assert_eq!(read(&database).await?, row);
        database.connection().clone().close().await?;
        fixture.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn restart_preserves_settings_and_repairs_missing_row() -> Result<()> {
    let mut fixture = Fixture::new().await;
    sign_in(&mut fixture).await;
    fixture.config.users_file = None;
    let database = connect(&fixture).await?;
    let reading = begin_read(database.connection()).await?;
    let tenants = tenants_without_creator(&reading).await?;
    let tenant = &tenants[0].id;
    let people = people_in_tenant(&reading, tenant).await?;
    let active = &people[0].id;
    reading.commit().await?;
    let removed = Uuid::now_v7().to_string();
    let library = seed_library(&fixture, &database).await?;
    let person = PersonDetails::new("bob".into(), "Bob".into())?;
    library
        .run_write(async |write| add_person(write, tenant, TenantKind::Org, &removed, person).await)
        .await?;
    library
        .run_write(async |write| remove_person(write, tenant, &removed).await)
        .await?;
    let creators = json!({"kind":"people", "person_ids":[active, removed]});
    let takers = json!({"kind":"people", "person_ids":[removed]});
    let mut change = Query::update();
    change
        .table(Alias::new("server_setting"))
        .value(Alias::new("max_spaces"), 7_i64)
        .value(Alias::new("max_agents_per_person"), 2_i64)
        .value(Alias::new("max_storage"), 1024_i64)
        .value(Alias::new("space_creators"), creators)
        .value(Alias::new("ownerless_takers"), takers);
    database.write(async |tx| tx.execute(&change).await).await?;
    let saved = read(&database).await?;
    drop(Server::builder(fixture.config.clone()).build().await?);
    assert_eq!(read(&database).await?, saved);
    database
        .write(async |tx| {
            tx.execute(Query::delete().from_table(Alias::new("server_setting")))
                .await
        })
        .await?;
    drop(Server::builder(fixture.config.clone()).build().await?);
    let repaired = read(&database).await?;
    assert_defaults(&repaired);
    assert_ne!(repaired.id, saved.id);
    database.connection().clone().close().await?;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn startup_backfill_preserves_settings_and_purge_removes_deleted_account() -> Result<()> {
    digest_defaults::run().await
}

#[tokio::test]
async fn concurrent_starts_insert_one_settings_row_after_migration() -> Result<()> {
    let fixture = Fixture::new().await;
    let database = connect(&fixture).await?;
    let boundary = WriteBoundary::default();
    let (events, received) = mpsc::channel();
    let starting = [0, 1].map(|index| {
        let (release, released) = mpsc::channel();
        let mut config = fixture.config.clone();
        config.org.bootstrap = false;
        config.data_directory = fixture.directory.path().join(index.to_string());
        config.storage.key_file = Some(fixture.directory.path().join("keys"));
        (
            release,
            settings_starter(config, events.clone(), released, boundary.clone()),
        )
    });
    for _ in 0..2 {
        received.recv_timeout(STARTUP_TIMEOUT)??;
    }
    let gate = block_initializers(&database).await?;
    for (release, _) in &starting {
        release.send(())?;
    }
    if database.connection().get_database_backend() == DbBackend::Sqlite {
        boundary.wait(4).await?;
    } else {
        wait_for_database_lock_waiters(database.connection(), 2, |_| true).await?;
    }
    assert!(starting.iter().all(|(_, task)| !task.is_finished()));
    gate.rollback().await?;
    for _ in 0..2 {
        received.recv_timeout(STARTUP_TIMEOUT)??;
    }
    for (_, task) in starting {
        task.join()
            .map_err(|_| anyhow::anyhow!("settings starter panicked"))?;
    }
    assert_defaults(&read(&database).await?);
    database.connection().clone().close().await?;
    fixture.close().await;
    Ok(())
}

#[derive(Clone, Debug, FromQueryResult, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Setting {
    id: Uuid,
    singleton: bool,
    max_spaces: Option<i64>,
    max_agents_per_person: Option<i64>,
    max_storage: Option<i64>,
    space_creators: Value,
    ownerless_takers: Value,
    created_at: DateTimeUtc,
    updated_at: DateTimeUtc,
}

async fn block_initializers(database: &Database) -> Result<DatabaseTransaction> {
    let gate = database.begin_write().await?;
    if database.connection().get_database_backend() == DbBackend::Postgres {
        let values = [
            ("id", Uuid::now_v7().into()),
            ("singleton", true.into()),
            ("space_creators", json!({"kind":"everyone"}).into()),
            ("ownerless_takers", json!({"kind":"server_admins"}).into()),
            ("created_at", DateTimeUtc::from(SystemTime::now()).into()),
            ("updated_at", DateTimeUtc::from(SystemTime::now()).into()),
        ];
        gate.execute(
            Query::insert()
                .into_table(Alias::new("server_setting"))
                .columns(values.iter().map(|(column, _)| Alias::new(*column)))
                .values_panic(values.map(|(_, value)| value)),
        )
        .await?;
    }
    Ok(gate)
}

pub(super) async fn connect(fixture: &Fixture) -> Result<Database> {
    Ok(Database::connect(
        &DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap(),
    )
    .await?)
}

async fn read(database: &Database) -> Result<Setting> {
    let rows = database
        .connection()
        .query_all(
            Query::select()
                .column(Asterisk)
                .from(Alias::new("server_setting")),
        )
        .await?;
    assert_eq!(rows.len(), 1);
    Ok(Setting::from_query_result(&rows[0], "")?)
}

fn assert_defaults(row: &Setting) {
    assert_eq!(row.id.get_version_num(), 7);
    assert!(row.singleton);
    assert_eq!(
        (row.max_spaces, row.max_agents_per_person, row.max_storage),
        (None, None, None)
    );
    assert_eq!(row.space_creators, json!({"kind":"everyone"}));
    assert_eq!(row.ownerless_takers, json!({"kind":"server_admins"}));
    assert_eq!(row.created_at, row.updated_at);
    assert!(row.created_at > DateTimeUtc::from(SystemTime::UNIX_EPOCH));
}
