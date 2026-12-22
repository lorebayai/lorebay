#[doc(hidden)]
#[macro_export]
macro_rules! __identity_store {
    () => {
        mod store {
            use ::std::collections::BTreeMap;
            use ::std::sync::{Arc, Mutex, OnceLock, PoisonError};

            use ::anyhow::{Context as _, Result, anyhow};
            use ::chrono::Utc;
            use ::futures_util::future::BoxFuture;
            use ::lorebay_auth::{
                AccountChangeError, AccountFeature, AccountFlow, AccountInbound, AccountStore,
                AccountStoreCapabilities, FlowMode, NewAccount, OutsideAccount, OutsideIdentity,
                SecondStep,
            };
            use ::lorebay_http::IdempotencyKey;
            use ::lorebay_types::Secret;
            use ::reqwest::Client;
            use ::serde_json::{Value, json};
            use ::typed_builder::TypedBuilder;
            use ::uuid::Uuid;

            #[derive(Clone, Debug, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub struct FakeHostedStore {
                url: String,
                client: Client,
                inbound: Arc<OnceLock<AccountInbound>>,
                identities: Arc<Mutex<BTreeMap<String, String>>>,
            }

            impl FakeHostedStore {
                pub fn new(url: String) -> Self {
                    Self::builder()
                        .url(url)
                        .client(Client::new())
                        .inbound(Arc::default())
                        .identities(Arc::default())
                        .build()
                }

                pub fn bind(&self, inbound: AccountInbound) -> Result<()> {
                    self.inbound
                        .set(inbound)
                        .map_err(|_| anyhow!("adapter already bound"))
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
                ) -> BoxFuture<'a, Result<()>> {
                    Box::pin(async move {
                        self.request(
                            "change_email",
                            json!({"subject": self.subject(account)?, "email": email}),
                        )
                        .await?;
                        self.inbound()?
                            .change_account_email(Uuid::parse_str(account)?, email, Utc::now())
                            .await?;
                        Ok(())
                    })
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
                ) -> BoxFuture<'a, Result<()>> {
                    Box::pin(async move {
                        self.request("set_password", json!({"subject": self.subject(account)?, "password": password.expose()})).await?;
                        Ok(())
                    })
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
