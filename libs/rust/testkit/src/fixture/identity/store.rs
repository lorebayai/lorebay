#[doc(hidden)]
#[macro_export]
macro_rules! __identity_store {
    () => {
        mod store {
            use ::std::collections::{BTreeMap, HashMap};
            use ::std::fmt::{Debug, Formatter, Result as FmtResult};
            use ::std::sync::{Arc, Mutex, OnceLock, PoisonError};

            use ::anyhow::{Context as _, Result, anyhow};
            use ::chrono::{DateTime, Utc};
            use ::futures_util::future::BoxFuture;
            use ::lorebay_auth::{
                AccountChangeError, AccountFeature, AccountFlow, AccountInbound, AccountStore,
                AccountStoreCapabilities, EmailChange, EmailChangeReason, EndedCounts, FlowMode,
                InboundError, NewAccount, OutsideAccount, OutsideIdentity, PasswordChangeReason,
                SecondStep, SessionsEnd,
            };
            use ::lorebay_http::IdempotencyKey;
            use ::lorebay_types::{Clock, Secret, SystemClock};
            use ::reqwest::Client;
            use ::serde_json::{Value, json};
            use ::typed_builder::TypedBuilder;
            use ::uuid::Uuid;

            type PasswordAttempt = (DateTime<Utc>, Option<EndedCounts>);
            type PasswordChanges = HashMap<(String, IdempotencyKey), PasswordAttempt>;
            type EmailChanges = HashMap<(String, IdempotencyKey), EmailChange>;

            struct ChangeCall<'a> {
                account: &'a str,
                session_id: Option<&'a str>,
                key: IdempotencyKey,
            }

            #[derive(Clone, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub struct FakeHostedStore {
                url: String,
                client: Client,
                inbound: Arc<OnceLock<AccountInbound>>,
                clock: Arc<Mutex<Arc<dyn Clock>>>,
                identities: Arc<Mutex<BTreeMap<String, String>>>,
                password_changes: Arc<Mutex<PasswordChanges>>,
                email_changes: Arc<Mutex<EmailChanges>>,
            }

            impl Debug for FakeHostedStore {
                fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
                    formatter
                        .debug_struct("FakeHostedStore")
                        .field("url", &self.url)
                        .finish_non_exhaustive()
                }
            }

            impl FakeHostedStore {
                pub fn new(url: String) -> Self {
                    Self::builder()
                        .url(url)
                        .client(Client::new())
                        .inbound(Arc::default())
                        .clock(Arc::new(Mutex::new(Arc::new(SystemClock) as Arc<dyn Clock>)))
                        .identities(Arc::default())
                        .password_changes(Arc::default())
                        .email_changes(Arc::default())
                        .build()
                }

                pub fn bind(&self, inbound: AccountInbound) -> Result<()> {
                    self.inbound
                        .set(inbound)
                        .map_err(|_| anyhow!("adapter already bound"))
                }

                pub fn use_clock(&self, clock: Arc<dyn Clock>) {
                    *self.clock.lock().unwrap_or_else(PoisonError::into_inner) = clock;
                }

                pub async fn request(&self, action: &str, body: Value) -> Result<Value> {
                    Ok(self
                        .client
                        .post(format!("{}/accounts/{action}", self.url))
                        .json(&body)
                        .send()
                        .await?
                        .error_for_status()?
                        .json()
                        .await?)
                }

                /// Provisions a fresh provider identity; Auth commits the account and org invitation.
                pub async fn provision_invitation(&self, account: NewAccount) -> Result<OutsideAccount> {
                    let value = self.create_provider_account(account).await?;
                    self.outside_account(&value)
                }

                async fn create_provider_account(&self, account: NewAccount) -> Result<Value> {
                    self.request("create", json!({"username": account.username,
                        "email": account.email,
                        "password": account.password.as_ref().map(Secret::expose)})).await
                }

                async fn post_change(&self, action: &str, body: Value) -> Result<Value, AccountChangeError> {
                    let response = self
                        .client
                        .post(format!("{}/accounts/{action}", self.url))
                        .json(&body)
                        .send()
                        .await
                        .map_err(|_| AccountChangeError::Unsettled)?;
                    let status = response.status();
                    let payload = response.json::<Value>().await;
                    if status.is_success() {
                        return payload.map_err(|_| AccountChangeError::Unsettled);
                    }
                    Err(payload.ok().and_then(|value| refusal_error(&value)).unwrap_or(AccountChangeError::Unsettled))
                }

                async fn run_password_change(
                    &self,
                    call: ChangeCall<'_>,
                    password: Secret<String>,
                    reason: PasswordChangeReason,
                ) -> Result<EndedCounts, AccountChangeError> {
                    let (inbound_reason, reason_name) = match reason {
                        PasswordChangeReason::Recovery => (SessionsEnd::PasswordRecovered, "recovery"),
                        PasswordChangeReason::Settings => (SessionsEnd::PasswordChanged, "settings"),
                        PasswordChangeReason::SetupLink => return Err(AccountChangeError::Unsupported),
                    };
                    let map_key = (call.account.to_owned(), call.key);
                    let existing = self
                        .password_changes
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&map_key)
                        .copied();
                    if let Some((_, Some(counts))) = existing {
                        return Ok(counts);
                    }
                    let subject = self.subject(call.account).map_err(|_| AccountChangeError::NotFound)?;
                    let account_id = Uuid::parse_str(call.account).map_err(|_| AccountChangeError::NotFound)?;
                    let inbound = self.inbound().map_err(|_| AccountChangeError::Unsettled)?;
                    let started = existing.map_or_else(|| self.now(), |(started, _)| started);
                    self.record_password_attempt(&map_key, started, None);
                    let body = json!({
                        "subject": subject,
                        "password": password.expose(),
                        "session_id": call.session_id,
                        "key": call.key.get().to_string(),
                        "reason": reason_name,
                    });
                    self.post_password_change(&map_key, body).await?;
                    let except = call.session_id.and_then(|id| Uuid::parse_str(id).ok());
                    let ended = inbound
                        .delete_account_sessions(account_id, except, inbound_reason, started)
                        .await
                        .map_err(inbound_change_error)?;
                    let counts = EndedCounts::builder()
                        .browsers(ended.browsers)
                        .cli_sign_ins(ended.cli_sign_ins)
                        .tokens(ended.tokens)
                        .build();
                    self.record_password_attempt(&map_key, started, Some(counts));
                    Ok(counts)
                }

                fn record_password_attempt(
                    &self,
                    map_key: &(String, IdempotencyKey),
                    started: DateTime<Utc>,
                    counts: Option<EndedCounts>,
                ) {
                    self.password_changes
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(map_key.clone(), (started, counts));
                }

                async fn post_password_change(
                    &self,
                    map_key: &(String, IdempotencyKey),
                    body: Value,
                ) -> Result<Value, AccountChangeError> {
                    self.post_change("set_password", body)
                        .await
                        .inspect_err(|error| {
                            if *error != AccountChangeError::Unsettled {
                                self.password_changes
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .remove(map_key);
                            }
                        })
                }

                async fn run_email_change(
                    &self,
                    call: ChangeCall<'_>,
                    email: &str,
                    reason: EmailChangeReason,
                ) -> Result<EmailChange, AccountChangeError> {
                    let map_key = (call.account.to_owned(), call.key);
                    if let Some(saved) = self
                        .email_changes
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&map_key)
                        .cloned()
                    {
                        return Ok(saved);
                    }
                    let reason_name = match reason {
                        EmailChangeReason::Profile => "profile",
                    };
                    let subject = self.subject(call.account).map_err(|_| AccountChangeError::NotFound)?;
                    let body = json!({
                        "subject": subject,
                        "email": email,
                        "session_id": call.session_id,
                        "key": call.key.get().to_string(),
                        "reason": reason_name,
                    });
                    let value = self.post_change("change_email", body).await?;
                    let mut addresses = Vec::new();
                    if let Some(previous) = value["previous_email"].as_str() {
                        addresses.push(previous.to_owned());
                    }
                    addresses.push(value["email"].as_str().unwrap_or(email).to_owned());
                    let change = EmailChange::builder().addresses(addresses).build();
                    self.email_changes
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(map_key, change.clone());
                    Ok(change)
                }

                fn now(&self) -> DateTime<Utc> {
                    self.clock
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .now()
                        .into()
                }

                fn inbound(&self) -> Result<&AccountInbound> {
                    self.inbound.get().context("adapter not bound")
                }

                fn subject(&self, account: &str) -> Result<String> {
                    self.identities
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(account)
                        .cloned()
                        .context("unmapped account")
                }

                fn outside_account(&self, value: &Value) -> Result<OutsideAccount> {
                    Ok(OutsideAccount::builder()
                        .issuer(self.url.clone())
                        .subject(value["subject"].as_str().context("missing provider subject")?)
                        .username(value["username"].as_str().map(str::to_owned))
                        .name(value["username"].as_str().map(str::to_owned))
                        .email(value["email"].as_str().map(str::to_owned))
                        .email_verified(true)
                        .build())
                }

                async fn account(&self, value: &Value) -> Result<String> {
                    let subject = value["subject"]
                        .as_str()
                        .context("missing provider subject")?;
                    let outside = self.outside_account(value)?;
                    let account = self.inbound()?.ensure_account(outside).await?.to_string();
                    self.identities
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(account.clone(), subject.to_owned());
                    Ok(account)
                }
            }

            fn refusal_error(value: &Value) -> Option<AccountChangeError> {
                match value["refusal"].as_str()? {
                    "platform_failure" => Some(AccountChangeError::PlatformFailure),
                    "sign_in_required" => Some(AccountChangeError::ProviderSignInRequired),
                    "email_unavailable" => Some(AccountChangeError::EmailUnavailable),
                    "password_unchanged" => Some(AccountChangeError::PasswordUnchanged),
                    "password_rule" => Some(AccountChangeError::PasswordRule {
                        sentence: value["sentence"]
                            .as_str()
                            .unwrap_or("Password rejected.")
                            .to_owned(),
                    }),
                    _ => None,
                }
            }

            fn inbound_change_error(error: InboundError) -> AccountChangeError {
                match error {
                    InboundError::AccountDeleted => AccountChangeError::AccountDeleted,
                    InboundError::NotFound => AccountChangeError::NotFound,
                    _ => AccountChangeError::Unsettled,
                }
            }

            impl AccountStore for FakeHostedStore {
                fn capabilities(&self) -> AccountStoreCapabilities {
                    AccountStoreCapabilities::builder()
                        .features(vec![
                            AccountFeature::EmailChange,
                            AccountFeature::EmailVerified,
                            AccountFeature::Password,
                            AccountFeature::Recovery,
                            AccountFeature::SetupLinks,
                            AccountFeature::SignUp,
                            AccountFeature::UsernameChange,
                        ])
                        .build()
                }

                fn change_email<'a>(
                    &'a self,
                    _credential: Option<&'a Secret<String>>,
                    account: &'a str,
                    email: &'a str,
                    session_id: Option<&'a str>,
                    key: IdempotencyKey,
                    reason: EmailChangeReason,
                ) -> BoxFuture<'a, Result<EmailChange, AccountChangeError>> {
                    Box::pin(self.run_email_change(ChangeCall { account, session_id, key }, email, reason))
                }

                fn check_password<'a>(
                    &'a self,
                    _credential: Option<&'a Secret<String>>,
                    username: &'a str,
                    password: &'a Secret<String>,
                ) -> BoxFuture<'a, Result<Option<String>>> {
                    Box::pin(async move {
                        let value = self
                            .request(
                                "check",
                                json!({"username": username, "password": password.expose()}),
                            )
                            .await?;
                        if value["subject"].is_null() {
                            return Ok(None);
                        }
                        Ok(Some(self.account(&value).await?))
                    })
                }

                fn create<'a>(
                    &'a self,
                    _credential: Option<&'a Secret<String>>,
                    account: NewAccount,
                ) -> BoxFuture<'a, Result<String>> {
                    Box::pin(async move {
                        let value = self.create_provider_account(account).await?;
                        self.account(&value).await
                    })
                }

                fn delete<'a>(
                    &'a self,
                    _credential: Option<&'a Secret<String>>,
                    identity: &'a OutsideIdentity,
                ) -> BoxFuture<'a, Result<()>> {
                    Box::pin(async move {
                        self.request(
                            "delete",
                            json!({"issuer": identity.issuer, "subject": identity.subject}),
                        )
                        .await?;
                        Ok(())
                    })
                }

                fn end_other_sessions<'a>(
                    &'a self,
                    _credential: Option<&'a Secret<String>>,
                    _session_id: &'a str,
                    _key: IdempotencyKey,
                ) -> BoxFuture<'a, Result<(), AccountChangeError>> {
                    Box::pin(async { Ok(()) })
                }

                fn flow_mode(&self, _flow: AccountFlow) -> Option<FlowMode> {
                    Some(FlowMode::Hosted)
                }

                fn second_step<'a>(
                    &'a self,
                    _credential: Option<&'a Secret<String>>,
                    _account: &'a str,
                    _session: &'a str,
                ) -> BoxFuture<'a, Result<SecondStep>> {
                    Box::pin(async { Ok(SecondStep::Off) })
                }

                fn set_password<'a>(
                    &'a self,
                    _credential: Option<&'a Secret<String>>,
                    account: &'a str,
                    password: Secret<String>,
                    session_id: Option<&'a str>,
                    key: IdempotencyKey,
                    reason: PasswordChangeReason,
                ) -> BoxFuture<'a, Result<EndedCounts, AccountChangeError>> {
                    Box::pin(self.run_password_change(ChangeCall { account, session_id, key }, password, reason))
                }

                fn start_recovery<'a>(
                    &'a self,
                    _credential: Option<&'a Secret<String>>,
                    email: &'a str,
                ) -> BoxFuture<'a, Result<()>> {
                    Box::pin(async move {
                        self.request("start_recovery", json!({"email": email}))
                            .await?;
                        Ok(())
                    })
                }
            }

        }
    };
}
