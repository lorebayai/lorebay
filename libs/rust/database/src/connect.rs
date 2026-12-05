#[cfg(feature = "sqlite")]
use std::fs::Permissions;
#[cfg(feature = "sqlite")]
use std::io::{ErrorKind, Result as IoResult};
#[cfg(feature = "sqlite")]
use std::os::unix::fs::PermissionsExt;
#[cfg(feature = "sqlite")]
use std::path::Path;
use std::time::Duration;

use sea_orm::{ConnAcquireErr, DatabaseConnection, DbErr};
#[cfg(feature = "sqlite")]
use tokio::fs;
use tokio::time::timeout;

#[cfg(feature = "sqlite")]
const DATABASE_MODE: u32 = 0o600;
const DATABASE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const DATABASE_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) async fn connect_with_timeout(
    connect: impl Future<Output = Result<DatabaseConnection, DbErr>>,
) -> Result<DatabaseConnection, DbErr> {
    // SeaORM maps connect_timeout to acquire_timeout, so startup needs its own bound.
    timeout(DATABASE_CONNECT_TIMEOUT, connect)
        .await
        .unwrap_or(Err(DbErr::ConnectionAcquire(ConnAcquireErr::Timeout)))
}

#[cfg(feature = "sqlite")]
pub(crate) async fn create_database(path: &Path) -> IoResult<()> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(DATABASE_MODE)
        .open(path)
        .await
    {
        Ok(file) => {
            file.set_permissions(Permissions::from_mode(DATABASE_MODE))
                .await
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}
