use std::fs;

use axum::body::Bytes;
use axum::extract::FromRef;
use lorebay_auth::AuthState;
use lorebay_database::Database;
use lorebay_server::{AppState, HostFiles, Server};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind,
    StorageError, erase, purge_functions,
};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::helpers::Fixture;

#[tokio::test]
async fn host_files_round_trip_and_delete() {
    let fixture = Fixture::new().await;
    let ([files, _], database) = open_files(&fixture, [Uuid::now_v7(), Uuid::now_v7()]).await;
    let path = format!("{}logo", files.prefix());
    let bytes = Bytes::from_static(b"picture");
    let len = bytes.len() as u64;
    files.write(&path, bytes.clone()).await.unwrap();
    assert_eq!(files.read(&path, len).await.unwrap(), bytes);
    assert!(
        matches!(files.read(&path, len - 1).await, Err(StorageError::TooLarge { limit }) if limit == len - 1)
    );
    assert!(matches!(
        files.write(&path, Bytes::new()).await,
        Err(StorageError::AlreadyExists(_))
    ));
    files.delete(&path).await.unwrap();
    assert!(matches!(
        files.read(&path, len).await,
        Err(StorageError::NotFound)
    ));
    files.delete(&path).await.unwrap();
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn host_files_refuse_paths_outside_tenant_prefix() {
    let fixture = Fixture::new().await;
    let ([files, other], database) = open_files(&fixture, [Uuid::now_v7(), Uuid::now_v7()]).await;
    for path in [
        "lorebay/file".into(),
        "ext/shared".into(),
        format!("{}logo", other.prefix()),
        format!("{}../file", files.prefix()),
        format!("{}/file", files.prefix()),
        String::new(),
    ] {
        assert!(matches!(
            files.write(&path, Bytes::new()).await,
            Err(StorageError::InvalidLocation(_))
        ));
        assert!(matches!(
            files.read(&path, 0).await,
            Err(StorageError::InvalidLocation(_))
        ));
        assert!(matches!(
            files.delete(&path).await,
            Err(StorageError::InvalidLocation(_))
        ));
    }
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn host_files_refuse_other_organization_bytes() {
    let fixture = Fixture::new().await;
    let ([first, second], database) = open_files(&fixture, [Uuid::now_v7(), Uuid::now_v7()]).await;
    let source = format!("{}logo", first.prefix());
    let target = format!("{}logo", second.prefix());
    first.write(&source, Bytes::new()).await.unwrap();
    second.write(&target, Bytes::new()).await.unwrap();
    let blobs = fixture.directory.path().join("blobs");
    fs::copy(blobs.join(source), blobs.join(&target)).unwrap();
    assert!(matches!(
        second.read(&target, 0).await,
        Err(StorageError::Corrupt)
    ));
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn host_files_unreadable_after_tenant_erasure() {
    let fixture = Fixture::new().await;
    let tenant = Uuid::now_v7();
    let ([files, _], database) = open_files(&fixture, [tenant, Uuid::now_v7()]).await;
    let path = format!("{}logo", files.prefix());
    files.write(&path, Bytes::new()).await.unwrap();
    let scope = Scope {
        kind: ScopeKind::Tenant,
        id: tenant,
    };
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let erasure = Erasure {
        scope,
        tenant_id: Some(tenant),
        space_id: None,
        cause: ErasureCause::Deletion,
        class: PurgeClass::Day,
    };
    database
        .write(async |tx| erase(tx, &registry, &[erasure], &ErasureParts::new()).await)
        .await
        .unwrap();
    assert!(
        matches!(files.read(&path, 0).await, Err(StorageError::ScopeErased(erased)) if erased == scope)
    );
    files.delete(&path).await.unwrap();
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

async fn open_files(fixture: &Fixture, tenants: [Uuid; 2]) -> ([HostFiles; 2], Database) {
    let (send, receive) = oneshot::channel();
    let router = Server::builder(fixture.config.clone())
        .initialize(move |state: &AppState| {
            let files = tenants.map(|tenant| state.host_files(tenant));
            let _ = send.send((files, AuthState::from_ref(state).database));
            Ok(())
        })
        .build()
        .await
        .unwrap();
    drop(router);
    receive.await.unwrap()
}
