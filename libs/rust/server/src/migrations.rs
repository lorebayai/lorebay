use lorebay_core_migration::Migrator as SpaceMigrator;
use sea_orm_migration::{MigrationTrait, MigratorTrait};

/// Every OSS crate's migrations, in file-number order; a host's own set runs after them.
pub fn oss_migrations() -> Vec<Box<dyn MigrationTrait>> {
    let mut migrations: Vec<_> = [
        // TODO(#341): replace with files 01 to 08, each from its crate's `migrations()`.
        SpaceMigrator::migrations(),
        lorebay_core::migrations(),
        lorebay_storage::migrations(),
        lorebay_http::migrations(),
        lorebay_jobs::migrations(),
        lorebay_live::migrations(),
        lorebay_notifications::migrations(),
        lorebay_audit::migrations(),
        lorebay_auth::migrations(),
        crate::migrations(),
    ]
    .into_iter()
    .flatten()
    .collect();
    // A crate's files aren't adjacent in the order, so the file names set it.
    migrations.sort_by(|left, right| left.name().cmp(right.name()));
    migrations
}
