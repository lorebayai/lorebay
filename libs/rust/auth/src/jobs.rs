use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_core::LibraryState;
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every, every_after};
use lorebay_storage::KeyProvider;
use lorebay_types::Clock;
use typed_builder::TypedBuilder;

use crate::Identity;
use crate::domain::account_change::run_job;

pub fn jobs(cleanup_interval: Duration, oauth_client_unused: Duration) -> Vec<Arc<dyn Job>> {
    vec![
        Arc::new(SignInCleanupJob {
            interval: cleanup_interval,
            unused_client: oauth_client_unused,
        }),
        Arc::new(AccountChangeJob),
        Arc::new(SigningKeysJob),
    ]
}

const ACCOUNT_CHANGES_LEASE: LeaseKey = LeaseKey::new(12);
const SIGN_IN_CLEANUP_LEASE: LeaseKey = LeaseKey::new(11);
const SIGNING_KEYS_RELOAD_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug)]
struct AccountChangeJob;

impl Job for AccountChangeJob {
    fn key(&self) -> &str {
        "account_changes"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(ACCOUNT_CHANGES_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(run_job(context))
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInCleanupJob {
    interval: Duration,
    unused_client: Duration,
}

impl Job for SignInCleanupJob {
    fn key(&self) -> &str {
        "sign_in_cleanup"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(SIGN_IN_CLEANUP_LEASE)
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let library = match context
            .parts()
            .get::<LibraryState>()
            .context("missing LibraryState")
        {
            Ok(library) => library,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let clock = match context
            .parts()
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")
        {
            Ok(clock) => clock,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let agent_timers = match context
            .parts()
            .get::<crate::AgentSignInTimers>()
            .context("missing AgentSignInTimers")
        {
            Ok(timers) => timers,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let tick_context = context.clone();
        let unused_client = self.unused_client;
        Box::pin(every_after(context, self.interval, async move || {
            let context = tick_context.clone();
            context
                .step(remove_round(
                    context.database(),
                    &library,
                    clock.as_ref(),
                    unused_client,
                    &agent_timers,
                ))
                .await;
            Ok(())
        }))
    }
}

async fn remove_round(
    database: &Database,
    library: &LibraryState,
    clock: &dyn Clock,
    unused_client_lifetime: Duration,
    agent_timers: &crate::AgentSignInTimers,
) {
    tracing::debug!("expired credential cleanup started");
    match crate::remove_expired_credentials(
        database,
        library,
        clock,
        unused_client_lifetime,
        agent_timers,
    )
    .await
    {
        Ok(removed) => tracing::info!(
            authorization_codes = removed.authorization_codes,
            consent_hand_offs = removed.consent_hand_offs,
            device_sign_in_requests = removed.device_sign_in_requests,
            person_sign_ins = removed.person_sign_ins,
            agent_sign_ins = removed.agent_sign_ins,
            refresh_token_history = removed.refresh_token_history,
            unused_clients = removed.unused_clients,
            "expired credential cleanup finished"
        ),
        Err(error) => tracing::error!(%error, "expired credential cleanup failed"),
    }
}

#[derive(Clone, Copy, Debug)]
struct SigningKeysJob;

impl Job for SigningKeysJob {
    fn key(&self) -> &str {
        "signing_keys"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Serve
    }

    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let identity = match context
            .parts()
            .get::<Arc<Identity>>()
            .context("missing Identity")
        {
            Ok(identity) => identity,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let keys = match context
            .parts()
            .get::<Arc<dyn KeyProvider>>()
            .context("missing KeyProvider")
        {
            Ok(keys) => keys,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let clock = match context
            .parts()
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")
        {
            Ok(clock) => clock,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let tick_context = context.clone();
        Box::pin(every(
            context,
            SIGNING_KEYS_RELOAD_INTERVAL,
            async move || {
                let context = tick_context.clone();
                context
                    .step(reload_round(
                        context.database(),
                        &identity,
                        keys.as_ref(),
                        clock.as_ref(),
                    ))
                    .await;
                Ok(())
            },
        ))
    }
}

async fn reload_round(
    database: &Database,
    identity: &Identity,
    keys: &dyn KeyProvider,
    clock: &dyn Clock,
) {
    if let Err(error) = identity.tokens.reload(database, keys, clock).await {
        tracing::error!(%error, "signing key reload failed");
    }
}
