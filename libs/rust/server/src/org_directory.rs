use std::sync::Arc;

use anyhow::{Context, Result, bail};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_auth::begin_org_write;
use lorebay_core::{
    LibraryState, NewTenant, Tenant, TenantDetails, TenantKind, WriteOutcome, change_tenant,
    create_tenant, tenants_without_creator,
};
use lorebay_database::Database;
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::OrgConfig;

/// Returns the bootstrap org's tenant ID, or None when no org is made.
pub trait OrgDirectory: Send + Sync {
    fn bootstrap<'a>(
        &'a self,
        library: &'a LibraryState,
        database: &'a Database,
    ) -> BoxFuture<'a, Result<Option<String>>>;
}

/// Makes or renames the creatorless org using the configured name and slug.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ConfigOrg {
    name: String,
    slug: String,
    default_name: bool,
    default_slug: bool,
}

/// Creates no org.
pub struct NoBootstrapOrg;

impl OrgDirectory for ConfigOrg {
    fn bootstrap<'a>(
        &'a self,
        library: &'a LibraryState,
        database: &'a Database,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        async move {
            if self.default_slug {
                tracing::info!("org.slug is not set; using the default {}", self.slug);
            }
            if self.default_name {
                tracing::info!("org.name is not set; using the default {}", self.name);
            }
            let transaction = begin_org_write(database).await?;
            match self.bootstrap_in(library, &transaction).await {
                Ok((id, outcome)) => {
                    match outcome {
                        Some(outcome) => {
                            library
                                .finish_write(
                                    transaction,
                                    &outcome.records,
                                    outcome.rate_limit_reservation,
                                )
                                .await?
                        }
                        None => library.finish_write(transaction, &[], None).await?,
                    }
                    Ok(Some(id))
                }
                Err(error) => {
                    transaction
                        .rollback()
                        .await
                        .with_context(|| format!("{error:#}; could not roll back org bootstrap"))?;
                    Err(error)
                }
            }
        }
        .boxed()
    }
}

impl ConfigOrg {
    async fn bootstrap_in(
        &self,
        library: &LibraryState,
        transaction: &DatabaseTransaction,
    ) -> Result<(String, Option<WriteOutcome<Tenant>>)> {
        let tenants = tenants_without_creator(transaction).await?;
        let input = TenantDetails::new(self.name.clone(), self.slug.clone().try_into()?)?;
        match tenants.as_slice() {
            [] => {
                let input = NewTenant::builder()
                    .kind(TenantKind::Org)
                    .creator_account_id(None)
                    .id(Uuid::now_v7().to_string())
                    .details(input)
                    .creator_person_id(None)
                    .build();
                let outcome = library
                    .run_write_in_transaction(transaction, async |write| {
                        create_tenant(write, None, input).await
                    })
                    .await
                    .context("could not bootstrap org using org.slug")?;
                Ok((outcome.value.id.clone(), Some(outcome)))
            }
            [tenant] if tenant.name == self.name && tenant.slug == self.slug => {
                Ok((tenant.id.clone(), None))
            }
            [tenant] => {
                let outcome = library
                    .run_write_in_transaction(transaction, async |write| {
                        change_tenant(write, None, &tenant.id, input, TenantKind::Org).await
                    })
                    .await
                    .context("could not rename org using org.slug")?;
                Ok((outcome.value.id.clone(), Some(outcome)))
            }
            _ => bail!(
                "org bootstrap found multiple tenants without a creator: {}",
                tenants
                    .iter()
                    .map(|tenant| tenant.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

impl OrgDirectory for NoBootstrapOrg {
    fn bootstrap<'a>(
        &'a self,
        _library: &'a LibraryState,
        _database: &'a Database,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        ready(Ok(None)).boxed()
    }
}

pub fn default_org_directory(config: &OrgConfig) -> Arc<dyn OrgDirectory> {
    if config.bootstrap {
        Arc::new(
            ConfigOrg::builder()
                .name(config.name_or_default())
                .slug(config.slug_or_default())
                .default_name(config.name.is_none())
                .default_slug(config.slug.is_none())
                .build(),
        )
    } else {
        Arc::new(NoBootstrapOrg)
    }
}
