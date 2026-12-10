#[doc(hidden)]
#[macro_export]
macro_rules! __identity_store {
    () => {
        mod store {
            use ::std::collections::BTreeMap;
            use ::std::sync::{Arc, Mutex, OnceLock, PoisonError};

            use ::anyhow::{Context as _, Result};
            use ::axum::extract::{Path, State};
            use ::axum::http::StatusCode;
            use ::axum::routing::post;
            use ::axum::{Json, Router};
            use ::chrono::Utc;
            use ::futures_util::future::BoxFuture;
            use ::lorebay_auth::{
                AccountFeature, AccountFlow, AccountInbound, AccountStore,
                AccountStoreCapabilities, FlowMode, NewAccount, OutsideAccount, OutsideIdentity,
                SecondStep,
            };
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

            #[derive(Clone, Debug, Default, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub struct CredentialState {
                state: Arc<Mutex<ProviderState>>,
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
                        .map_err(|_| ::anyhow::anyhow!("adapter already bound"))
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

                async fn account(&self, value: &Value) -> Result<String> {
                    let subject = value["subject"]
                        .as_str()
                        .context("missing provider subject")?;
                    let outside = OutsideAccount::builder()
                        .issuer(self.url.clone())
                        .subject(subject)
                        .username(value["username"].as_str().map(str::to_owned))
                        .name(value["username"].as_str().map(str::to_owned))
                        .email(value["email"].as_str().map(str::to_owned))
                        .email_verified(true)
                        .build();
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
                            AccountFeature::SignUp,
                            AccountFeature::Password,
                            AccountFeature::Recovery,
                            AccountFeature::EmailChange,
                            AccountFeature::EmailVerified,
                            AccountFeature::UsernameChange,
                            AccountFeature::SetupLinks,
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
                        let value = self.request("create", json!({"username": account.username,
                            "email": account.email, "password": account.password.as_ref().map(Secret::expose)})).await?;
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

            impl CredentialState {
                pub fn requests(&self) -> Vec<String> {
                    self.state
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .requests
                        .clone()
                }
            }

            pub(super) fn credential_routes(state: CredentialState) -> Router {
                Router::new()
                    .route("/accounts/{action}", post(credential_request))
                    .with_state(state)
            }

            #[derive(Clone, Debug, Default, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            struct ProviderState {
                accounts: BTreeMap<String, Value>,
                requests: Vec<String>,
            }

            async fn credential_request(
                State(state): State<CredentialState>,
                Path(action): Path<String>,
                Json(body): Json<Value>,
            ) -> Result<Json<Value>, StatusCode> {
                let mut state = state.state.lock().unwrap_or_else(PoisonError::into_inner);
                state.requests.push(action.clone());
                let output = match action.as_str() {
                    "check" => state
                        .accounts
                        .values()
                        .find(|value| {
                            value["username"] == body["username"]
                                && value["password"] == body["password"]
                        })
                        .cloned()
                        .unwrap_or(json!({"subject": null})),
                    "create" => {
                        let subject = Uuid::now_v7().to_string();
                        let mut value = body;
                        value["subject"] = json!(subject);
                        state.accounts.insert(subject, value.clone());
                        value
                    }
                    "delete" => {
                        state
                            .accounts
                            .remove(body["subject"].as_str().ok_or(StatusCode::BAD_REQUEST)?);
                        json!({})
                    }
                    "start_recovery" => json!({}),
                    _ => update_credential(&mut state, &action, &body)?,
                };
                Ok(Json(output))
            }

            fn update_credential(
                state: &mut ProviderState,
                action: &str,
                body: &Value,
            ) -> Result<Value, StatusCode> {
                let subject = body["subject"].as_str().ok_or(StatusCode::BAD_REQUEST)?;
                let value = state
                    .accounts
                    .get_mut(subject)
                    .ok_or(StatusCode::UNAUTHORIZED)?;
                match action {
                    "change_email" => value["email"] = body["email"].clone(),
                    "set_password" => value["password"] = body["password"].clone(),
                    "identity" => {}
                    _ => return Err(StatusCode::NOT_FOUND),
                }
                Ok(value.clone())
            }
        }
        pub use store::FakeHostedStore;
    };
}
