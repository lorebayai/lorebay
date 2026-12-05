use lorebay_core::{
    Caller, TenantError, read_space, tenant_slug_availability, tenants_by_id, tenants_by_slug,
};
use sea_orm::TransactionTrait;
use tokio::sync::mpsc;

use super::helpers::{
    FIRST_TENANT_ID, Gates, Pause, SECOND_TENANT_ID, new_space, next_pid, spawn_tenant,
    with_postgres,
};

#[tokio::test]
async fn create_tenant_refuses_duplicate_slug_when_creates_race() {
    with_postgres(async |fixture| {
        let held = Pause::default();
        let first = fixture.state_with(
            Gates {
                before_commit: Some(held.gate()),
                ..Gates::default()
            },
            false,
        );
        let winner = Caller {
            tenant_id: FIRST_TENANT_ID.to_owned(),
            ..fixture.person.clone()
        };
        let creating = spawn_tenant(first, winner.clone());
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(
            Gates {
                report_pid: Some(report_pid),
                ..Gates::default()
            },
            false,
        );
        let loser = Caller {
            tenant_id: SECOND_TENANT_ID.to_owned(),
            ..fixture.person.clone()
        };
        let duplicate = spawn_tenant(second, loser);
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        let tenant = creating.await.unwrap().unwrap();
        let TenantError::SlugTaken { suggestion } = duplicate.await.unwrap().unwrap_err() else {
            panic!("expected a refused slug with a suggestion");
        };
        let transaction = fixture.database.begin().await.unwrap();
        let read = tenants_by_slug(&transaction, &["acme".to_owned()])
            .await
            .unwrap();
        assert_eq!(read["acme"].id, winner.tenant_id);
        assert_eq!(read["acme"].name, "Acme");
        assert_eq!(read["acme"].creator_person_id, winner.person_id);
        assert_eq!(read["acme"].created_at, tenant.created_at);
        assert!(tenant.created_at > 0);
        let ids = tenants_by_id(
            &transaction,
            &[winner.tenant_id, SECOND_TENANT_ID.to_owned()],
        )
        .await
        .unwrap();
        assert_eq!(ids.len(), 1);
        assert_ne!(suggestion, "acme");
        let availability = tenant_slug_availability(&transaction, &suggestion.try_into().unwrap())
            .await
            .unwrap();
        assert!(availability.available);
        assert!(availability.suggestion.is_none());
        transaction.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn create_space_assigns_distinct_numbers_when_creates_race_in_tenant() {
    with_postgres(async |fixture| {
        let held = Pause::default();
        let first = fixture.state_with(
            Gates {
                before_commit: Some(held.gate()),
                ..Gates::default()
            },
            false,
        );
        let caller = fixture.person.clone();
        let creating = tokio::spawn(async move {
            first
                .run_write(async |write| new_space(write, &caller).await)
                .await
        });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(
            Gates {
                report_pid: Some(report_pid),
                ..Gates::default()
            },
            false,
        );
        let caller = fixture.person.clone();
        let concurrent = tokio::spawn(async move {
            second
                .run_write(async |write| new_space(write, &caller).await)
                .await
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        let (first, first_ref) = creating.await.unwrap().unwrap();
        let (second, second_ref) = concurrent.await.unwrap().unwrap();
        assert_eq!(first.key, "SPACE-1");
        assert_eq!(second.key, "SPACE-2");
        assert_eq!((first_ref.number, second_ref.number), (1, 2));
        assert_ne!(first_ref.id, second_ref.id);
        for space in [first, second] {
            let read = read_space(&fixture.state, &fixture.person, &space.key)
                .await
                .unwrap();
            assert_eq!(read.key, space.key);
            assert_eq!(read.name, space.name);
            assert_eq!(read.summary, space.summary);
        }
    })
    .await;
}
