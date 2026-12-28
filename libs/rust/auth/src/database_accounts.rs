use std::fmt::Display;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, anyhow};
use argon2::Params;
use argon2::password_hash::phc::PasswordHash;
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{LibraryState, TenantSlug};
use lorebay_database::{Database, DatabaseTimeout, begin_read};
use lorebay_http::{IdempotencyKey, RateLimitReservation, RateLimitStore};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::{Clock, HashKey, Secret, unix_millis};
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, timeout_at};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use crate::account_store::refuse_change;
use crate::domain::access::AccessError;
use crate::domain::account::{NewAccountRow, create_database_account};
use crate::domain::account_deletion::account_is_live_in;
use crate::domain::account_deletion::refuse_deleted_account;
use crate::domain::account_link::{self, IssueLink};
use crate::domain::password::{hash_password_with, password_cost, verify_password};
use crate::domain::random_id;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::domain::write::finish_write;
use crate::rate_limit::FixedRateLimit;
use crate::rate_limit::hash_key;
use crate::repository::account::AccountRepository;
use crate::repository::account_identity::AccountIdentityRepository;
use crate::repository::account_password::AccountPasswordRepository;
use crate::sign_up_policy::address::address_key;
use crate::{
    AccountChangeError, AccountFeature, AccountFlow, AccountStore, AccountStoreCapabilities,
    AuthState, Config, EmailChange, EmailChangeReason, EndedCounts, FlowMode, LinkedIdentity,
    NewAccount, OutsideIdentity, PasswordChangeReason, PasswordSettings, PasswordWay, SecondStep,
    WaysToSignIn, messages, normalized_address,
};
use crate::{AccountMail, Settings};

/// Keeps local account credentials in the server's database.
pub struct DatabaseAccounts {
    bound: OnceLock<BoundDatabase>,
    library: OnceLock<Weak<LibraryState>>,
    mail: OnceLock<Arc<dyn AccountMail>>,
}

#[derive(Debug, Error)]
pub enum PasswordError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    /// Longer than `sign_in.advanced.password_max_length`, which it carries.
    #[error("{}", self.message().english())]
    TooLong(usize),
    /// Shorter than `sign_in.password_min_length`, which it carries.
    #[error("{}", self.message().english())]
    TooShort(usize),
}

impl PasswordError {
    pub(crate) fn message(&self) -> Message {
        let count = |value: usize| MessageValue::Count(i64::try_from(value).unwrap_or(i64::MAX));
        match self {
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::TooLong(max) => message!(
                messages,
                "auth-validation-failed-password-too-long",
                max = count(*max)
            ),
            Self::TooShort(min) => message!(
                messages,
                "auth-validation-failed-password-too-short",
                min = count(*min)
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PasswordSet {
    Changed,
    Unchanged,
}

#[derive(Clone, Debug)]
pub struct PreparedPassword {
    hash: Secret<String>,
    compared: Option<(Secret<String>, bool)>,
    prepared_at: SystemTime,
}

impl Default for DatabaseAccounts {
    fn default() -> Self {
        Self {
            bound: OnceLock::new(),
            library: OnceLock::new(),
            mail: OnceLock::new(),
        }
    }
}

impl DatabaseAccounts {
    /// Makes credentials available after the server opens its database.
    pub async fn bind(
        &self,
        database: Database,
        config: &Config,
        settings: &Settings,
        (clock, rate_limits): (Arc<dyn Clock>, Arc<dyn RateLimitStore>),
    ) -> Result<()> {
        let rule = &settings.password;
        let hash_key = hash_key(config)?;
        let cost = password_cost(&rule.hash)?;
        let dummy_hash = spawn_blocking(move || {
            let password = Secret::from(random_id()?);
            hash_password_with(password.expose(), cost)
        })
        .await??;
        self.bound
            .set(BoundDatabase {
                recovery_window: recovery_window(
                    database.write_time(),
                    settings.quick_request_timeout,
                ),
                database,
                clock,
                hash_key,
                dummy_hash,
                password_checks: Arc::new(Semaphore::new(rule.hash.checks_at_once)),
                rule: rule.clone(),
                recovery_lifetime: settings.links.recovery,
                email_window: settings.email_address_window.clone(),
                rate_limits,
            })
            .map_err(|_| anyhow!("database accounts are already bound"))
    }

    pub(crate) fn account_mail(&self) -> Option<Arc<dyn AccountMail>> {
        self.mail.get().cloned()
    }

    /// Enables emailed account links before discovery reads the store's capabilities.
    pub fn bind_mail(&self, mail: Arc<dyn AccountMail>) -> Result<()> {
        self.mail
            .set(mail)
            .map_err(|_| anyhow!("account mail is already bound"))
    }

    /// Shares the server's write adapters without retaining its caller resolver.
    pub fn bind_library(&self, library: &Arc<LibraryState>) -> Result<()> {
        self.library
            .set(Arc::downgrade(library))
            .map_err(|_| anyhow!("database account write adapters are already bound"))
    }

    /// The slots password checks share, once bound.
    pub(crate) fn password_checks(&self) -> Option<Arc<Semaphore>> {
        let bound = self.bound.get()?;
        Some(Arc::clone(&bound.password_checks))
    }

    fn database(&self) -> Result<&BoundDatabase> {
        self.bound.get().context("database accounts are not bound")
    }

    /// Starts a write in the database that keeps the accounts.
    pub(crate) async fn begin_write(&self) -> Result<DatabaseTransaction> {
        Ok(self.database()?.database.begin_write().await?)
    }

    async fn sign_in(&self, login: &str, password: &Secret<String>) -> Result<Option<String>> {
        let bound = self.database()?;
        let login = canonical_login(login);
        let row = AccountRepository::builder()
            .connection(bound.database.connection())
            .build()
            .login_row(&login, &bound.hash_key)
            .await?;
        let stored = row.and_then(|(id, hash, _)| hash.map(|hash| (id, hash)));
        let hash = stored
            .as_ref()
            .map_or(&bound.dummy_hash, |(_, hash)| hash)
            .clone();
        let password = password.clone();
        let cost = password_cost(&bound.rule.hash)?;
        let (matches, replacement) =
            spawn_blocking(move || verify_and_rehash(&password, &hash, cost)).await??;
        let Some((id, previous)) = stored.filter(|_| matches) else {
            return Ok(None);
        };
        if let Some(replacement) = replacement
            && replace_hash(&bound.database, id, &previous, &replacement)
                .await
                .is_err()
        {
            tracing::warn!(account_id = %id, "could not refresh password hash parameters");
        }
        Ok(Some(id.to_string()))
    }

    async fn create_account(&self, account: NewAccount) -> Result<String> {
        let bound = self.database()?;
        let library = self
            .library
            .get()
            .and_then(Weak::upgrade)
            .context("database account write adapters are not bound")?;
        let username = TenantSlug::try_from(account.username)?;
        let password = match account.password {
            Some(password) => {
                let password = password_rule(&password, &bound.rule)?;
                let now = bound.clock.now();
                let slots = (&bound.password_checks, &bound.rule);
                Some(prepare_in_slot(slots, password, None, now).await?)
            }
            None => None,
        };
        let row = NewAccountRow::builder()
            .name(username.as_str())
            .time_zone("UTC")
            .email(account.email)
            .username_confirmed(true)
            .created_at(DateTime::<Utc>::from(bound.clock.now()).fixed_offset())
            .build();
        let transaction = bound.database.begin_write().await?;
        let result =
            create_database_account(&library, &transaction, &username, row, password.as_ref())
                .await;
        finish_write(&library, transaction, result, "database account creation")
            .await
            .map(|id| id.to_string())
    }
}

impl DatabaseAccounts {
    async fn recover(&self, email: &str) -> Result<()> {
        let deadline = Instant::now() + self.database()?.recovery_window;
        self.recover_until(email, deadline).await
    }

    pub(crate) async fn recover_until(&self, email: &str, deadline: Instant) -> Result<()> {
        if Instant::now() >= deadline {
            return Err(DatabaseTimeout.into());
        }
        let mail = self
            .mail
            .get()
            .context("account mail is not configured")?
            .clone();
        let bound = self.database()?;
        let library = self
            .library
            .get()
            .and_then(Weak::upgrade)
            .context("database account write adapters are not bound")?;
        let Some(email) = normalized_address(email) else {
            return Ok(());
        };
        let key = address_key(&bound.hash_key, &email);
        let tx = timeout_at(deadline, bound.database.begin_write())
            .await
            .map_err(|_| DatabaseTimeout)??;
        let mut reservations = Vec::new();
        let result = match timeout_at(
            deadline,
            bound.prepare_recovery(&tx, &key, &mut reservations),
        )
        .await
        {
            Ok(result) if Instant::now() < deadline => result,
            _ => Err(DatabaseTimeout.into()),
        };
        let outcome = match result {
            Ok(email) => library.finish_write(tx, &[], None).await.map(|()| email),
            Err(error) => {
                if tx.rollback().await.is_err() {
                    tracing::warn!("could not roll back recovery link");
                }
                Err(error)
            }
        };
        if outcome.is_err() {
            for reservation in reservations {
                if bound
                    .rate_limits
                    .release_reservation(reservation)
                    .await
                    .is_err()
                {
                    tracing::warn!("could not release account link attempt");
                }
            }
        }
        if let Some(email) = outcome? {
            tokio::spawn(async move {
                mail.send(email).await;
            });
        }
        Ok(())
    }
}

impl BoundDatabase {
    async fn prepare_recovery(
        &self,
        tx: &DatabaseTransaction,
        key: &str,
        reservations: &mut Vec<RateLimitReservation>,
    ) -> Result<Option<crate::AccountEmail>> {
        let accounts = AccountRepository { connection: tx };
        let Some(account) = accounts.by_verified_email_key(key).await? else {
            return Ok(None);
        };
        let Some(account) = accounts.lock_for_no_key_update(account.id).await? else {
            return Ok(None);
        };
        if account.stopped_at.is_some()
            || account.email_key.as_deref() != Some(key)
            || account.email_verified_at.is_none()
            || !account_is_live_in(tx, account.id).await?
        {
            return Ok(None);
        }
        let now = DateTime::<Utc>::from(self.clock.now());
        let expires_at = now + self.recovery_lifetime;
        account_link::issue_in(
            tx,
            IssueLink::builder()
                .account(&account)
                .address_key(key)
                .hash_key(&self.hash_key)
                .expires_at(expires_at)
                .now(now)
                .limiter(self.rate_limits.as_ref())
                .window(&self.email_window)
                .build(),
            reservations,
        )
        .await
    }
}

impl AccountStore for DatabaseAccounts {
    fn capabilities(&self) -> AccountStoreCapabilities {
        let mut features = vec![
            AccountFeature::SignUp,
            AccountFeature::Password,
            AccountFeature::EmailVerified,
            AccountFeature::UsernameChange,
            AccountFeature::SetupLinks,
        ];
        if self.mail.get().is_some() {
            features.push(AccountFeature::Recovery);
            features.push(AccountFeature::EmailChange);
        }
        AccountStoreCapabilities::builder()
            .features(features)
            .confirmation_link(self.mail.get().is_some())
            .build()
    }

    fn change_email<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account_id: &'a str,
        _email: &'a str,
        _session_id: Option<&'a str>,
        _key: IdempotencyKey,
        _reason: EmailChangeReason,
    ) -> BoxFuture<'a, Result<EmailChange, AccountChangeError>> {
        refuse_change()
    }

    fn check_password<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        username: &'a str,
        password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        self.sign_in(username, password).boxed()
    }

    fn create<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        account: NewAccount,
    ) -> BoxFuture<'a, Result<String>> {
        self.create_account(account).boxed()
    }

    fn database_accounts(self: Arc<Self>) -> Option<Arc<Self>> {
        Some(self)
    }

    fn delete<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _identity: &'a OutsideIdentity,
    ) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }

    fn end_other_sessions<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _session_id: &'a str,
        _key: IdempotencyKey,
    ) -> BoxFuture<'a, Result<(), AccountChangeError>> {
        Box::pin(async { Ok(()) })
    }

    fn flow_mode(&self, flow: AccountFlow) -> Option<FlowMode> {
        match flow {
            AccountFlow::SessionToken | AccountFlow::SignUp => Some(FlowMode::Run),
            AccountFlow::EmailChange | AccountFlow::Recovery if self.mail.get().is_some() => {
                Some(FlowMode::Run)
            }
            _ => None,
        }
    }

    fn second_step<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account_id: &'a str,
        _session_id: &'a str,
    ) -> BoxFuture<'a, Result<SecondStep>> {
        ready(Ok(SecondStep::Off)).boxed()
    }

    fn set_password<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        password: Secret<String>,
        _session_id: Option<&'a str>,
        _key: IdempotencyKey,
        _reason: PasswordChangeReason,
    ) -> BoxFuture<'a, Result<EndedCounts, AccountChangeError>> {
        async move {
            let Ok(id) = Uuid::parse_str(account_id) else {
                return Err(AccountChangeError::NotFound);
            };
            let bound = self.database().map_err(platform_failure)?;
            let prepared = prepare_for_account(
                &bound.database,
                (&bound.password_checks, &bound.rule),
                Some(id),
                password,
                bound.clock.now(),
            )
            .await
            .map_err(password_change_error)?;
            let transaction = bound
                .database
                .begin_write()
                .await
                .map_err(platform_failure)?;
            let accounts = AccountRepository::builder()
                .connection(&transaction)
                .build();
            if accounts
                .lock_for_no_key_update(id)
                .await
                .map_err(platform_failure)?
                .is_none()
            {
                return Err(AccountChangeError::NotFound);
            }
            match refuse_deleted_account(&transaction, id).await {
                Ok(()) => {}
                Err(AccessError::AccountDeleted) => return Err(AccountChangeError::AccountDeleted),
                Err(error) => return Err(platform_failure(error)),
            }
            match set_locked_password_in(&transaction, id, &prepared)
                .await
                .map_err(platform_failure)?
            {
                PasswordSet::Changed => {}
                PasswordSet::Unchanged => return Err(AccountChangeError::PasswordUnchanged),
            }
            bound
                .database
                .commit_write(transaction)
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, "database password commit failed");
                    AccountChangeError::Unsettled
                })?;
            Ok(EndedCounts::default())
        }
        .boxed()
    }

    fn start_recovery<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        email: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        self.recover(email).boxed()
    }

    fn ways_to_sign_in<'a>(
        &'a self,
        account_id: &'a str,
    ) -> BoxFuture<'a, Result<WaysToSignIn, AccountChangeError>> {
        async move {
            let bound = self.database().map_err(read_failure)?;
            let id = require_stored_id(account_id).map_err(read_failure)?;
            let transaction = begin_read(bound.database.connection())
                .await
                .map_err(read_failure)?;
            let set_at = AccountPasswordRepository::builder()
                .connection(&transaction)
                .build()
                .set_at(id)
                .await
                .map_err(read_failure)?;
            let rows = AccountIdentityRepository::builder()
                .connection(&transaction)
                .build()
                .listed_by_account(id)
                .await
                .map_err(read_failure)?;
            transaction.commit().await.map_err(read_failure)?;
            let identities = rows
                .into_iter()
                .map(|row| {
                    let (Some(provider), Some(address)) = (row.provider, row.address) else {
                        return Err(read_failure(
                            "listed account identity is missing provider or address",
                        ));
                    };
                    Ok(LinkedIdentity::builder()
                        .id(row.id.to_string())
                        .provider(provider)
                        .address(address)
                        .linked_at(row.linked_at.to_utc())
                        .build())
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(WaysToSignIn::builder()
                .password(set_at.map(|time| PasswordWay::builder().set_at(time.to_utc()).build()))
                .identities(identities)
                .build())
        }
        .boxed()
    }
}

/// Validates and hashes a password before opening a write transaction.
pub async fn prepare_password(
    state: &AuthState,
    account_id: Option<Uuid>,
    password: Secret<String>,
) -> Result<PreparedPassword, PasswordError> {
    prepare_for_account(
        &state.database,
        (&state.identity.password_checks, &state.settings.password),
        account_id,
        password,
        state.clock.now(),
    )
    .await
}

/// Sets the prepared password in the caller's write, refusing deleted accounts.
pub async fn set_password_in(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    prepared: &PreparedPassword,
) -> Result<PasswordSet, DbErr> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    // The account row orders deletion and concurrent writes even before a password exists.
    accounts
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or(DbErr::RecordNotFound("account".into()))?;
    refuse_deleted_account(transaction, account_id)
        .await
        .map_err(|error| match error {
            AccessError::Database(error) => error,
            _ => DbErr::Custom(error.to_string()),
        })?;
    set_locked_password_in(transaction, account_id, prepared).await
}

async fn set_locked_password_in(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    prepared: &PreparedPassword,
) -> Result<PasswordSet, DbErr> {
    let passwords = AccountPasswordRepository::builder()
        .connection(transaction)
        .build();
    let stored = passwords.lock(account_id).await?;
    if let Some(((current, _), (compared, true))) = stored.as_ref().zip(prepared.compared.as_ref())
        && current.expose() == compared.expose()
    {
        return Ok(PasswordSet::Unchanged);
    }
    let millis =
        unix_millis(prepared.prepared_at).map_err(|error| DbErr::Custom(error.to_string()))?;
    let now = stored_time(millis)?;
    // The time only moves forward, so a sign-in that checked the former password sees the change.
    let set_at = stored.map_or(now, |(_, former)| {
        now.max(former + TimeDelta::milliseconds(1))
    });
    passwords.upsert(account_id, &prepared.hash, set_at).await?;
    account_link::end_password_links_in(transaction, account_id).await?;
    Ok(PasswordSet::Changed)
}

fn password_change_error(error: PasswordError) -> AccountChangeError {
    match error {
        PasswordError::TooLong(_) | PasswordError::TooShort(_) => {
            AccountChangeError::PasswordRule {
                sentence: error.message(),
            }
        }
        PasswordError::Database(error) => platform_failure(error),
        PasswordError::Internal(error) => platform_failure(error),
    }
}

fn platform_failure(error: impl Display) -> AccountChangeError {
    tracing::error!(error = %error, "database password change failed");
    AccountChangeError::PlatformFailure
}

fn read_failure(error: impl Display) -> AccountChangeError {
    tracing::error!(error = %error, "database ways-to-sign-in read failed");
    AccountChangeError::PlatformFailure
}

pub(crate) enum Login {
    Address(String),
    Username(String),
}

impl Login {
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Address(value) | Self::Username(value) => value,
        }
    }
}

pub(crate) fn canonical_login(input: &str) -> Login {
    let trimmed = input.trim();
    if trimmed.contains('@') {
        Login::Address(normalized_address(trimmed).unwrap_or_else(|| trimmed.to_lowercase()))
    } else {
        Login::Username(trimmed.to_owned())
    }
}

struct BoundDatabase {
    database: Database,
    clock: Arc<dyn Clock>,
    hash_key: HashKey,
    dummy_hash: Secret<String>,
    password_checks: Arc<Semaphore>,
    rule: PasswordSettings,
    recovery_lifetime: Duration,
    recovery_window: Duration,
    email_window: FixedRateLimit,
    rate_limits: Arc<dyn RateLimitStore>,
}

pub(crate) fn recovery_window(write_time: Duration, quick_request_timeout: Duration) -> Duration {
    // Leave half the request budget for validation and response handling.
    write_time.min(quick_request_timeout / 2)
}

pub(crate) fn password_rule(
    password: &Secret<String>,
    rule: &PasswordSettings,
) -> Result<Secret<String>, PasswordError> {
    let normalized = Secret::from(password.expose().nfkc().collect::<String>());
    let count = normalized.expose().chars().count();
    if count < rule.min_length {
        Err(PasswordError::TooShort(rule.min_length))
    } else if count > rule.max_length {
        Err(PasswordError::TooLong(rule.max_length))
    } else {
        Ok(normalized)
    }
}

async fn prepare_for_account(
    database: &Database,
    (slots, rule): (&Arc<Semaphore>, &PasswordSettings),
    account_id: Option<Uuid>,
    password: Secret<String>,
    now: SystemTime,
) -> Result<PreparedPassword, PasswordError> {
    let password = password_rule(&password, rule)?;
    let compared = match account_id {
        Some(id) => {
            AccountPasswordRepository::builder()
                .connection(database.connection())
                .build()
                .hash(id)
                .await?
        }
        None => None,
    };
    prepare_in_slot((slots, rule), password, compared, now).await
}

async fn prepare_in_slot(
    (slots, rule): (&Arc<Semaphore>, &PasswordSettings),
    password: Secret<String>,
    current: Option<Secret<String>>,
    prepared_at: SystemTime,
) -> Result<PreparedPassword, PasswordError> {
    let cost = password_cost(&rule.hash)?;
    let slot = Arc::clone(slots)
        .acquire_owned()
        .await
        .map_err(anyhow::Error::from)?;
    spawn_blocking(move || {
        // The worker retains its slot when the request is cancelled.
        let _slot = slot;
        let compared = current
            .map(|hash| {
                verify_password(password.expose(), hash.expose()).map(|matched| (hash, matched))
            })
            .transpose()?;
        let hash = hash_password_with(password.expose(), cost)?;
        Ok(PreparedPassword {
            hash,
            compared,
            prepared_at,
        })
    })
    .await
    .map_err(anyhow::Error::from)?
}

fn verify_and_rehash(
    password: &Secret<String>,
    hash: &Secret<String>,
    cost: Params,
) -> Result<(bool, Option<Secret<String>>)> {
    let password = Secret::from(password.expose().nfkc().collect::<String>());
    if !verify_password(password.expose(), hash.expose())? {
        return Ok((false, None));
    }
    let parsed = PasswordHash::new(hash.expose()).map_err(|_| anyhow!("invalid password hash"))?;
    // The parsed digest supplies a length that the configured parameters leave implicit.
    if Params::try_from(&parsed.params).map_err(|_| anyhow!("invalid password hash parameters"))?
        == cost
        && parsed
            .hash
            .is_some_and(|output| output.len() == Params::DEFAULT_OUTPUT_LEN)
    {
        return Ok((true, None));
    }
    let replacement = hash_password_with(password.expose(), cost)
        .inspect_err(|_| {
            tracing::warn!("could not hash password with current parameters");
        })
        .ok();
    Ok((true, replacement))
}

async fn replace_hash(
    database: &Database,
    id: Uuid,
    previous: &Secret<String>,
    replacement: &Secret<String>,
) -> Result<(), DbErr> {
    let transaction = database.begin_write().await?;
    AccountRepository::builder()
        .connection(&transaction)
        .build()
        .lock_for_no_key_update(id)
        .await?;
    let passwords = AccountPasswordRepository::builder()
        .connection(&transaction)
        .build();
    // A concurrent replacement or deletion wins over a parameter refresh.
    if let Some((current, set_at)) = passwords.lock(id).await?
        && current.expose() == previous.expose()
    {
        passwords.upsert(id, replacement, set_at).await?;
    }
    database.commit_write(transaction).await
}
