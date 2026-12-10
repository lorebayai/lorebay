#[doc(hidden)]
#[macro_export]
macro_rules! __identity_issuer {
    () => {
        mod issuer {
            use ::std::sync::{Arc, Mutex, PoisonError};

            use ::anyhow::{Result, anyhow};
            use ::aws_lc_rs::rand::SystemRandom;
            use ::aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
            use ::axum::extract::State;
            use ::axum::http::StatusCode;
            use ::axum::routing::get;
            use ::axum::{Json, Router};
            use ::jsonwebtoken::jwk::{Jwk, PublicKeyUse};
            use ::jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
            use ::lorebay_auth::{ClaimsConfig, IssuerConfig};
            use ::lorebay_http::serve;
            use ::lorebay_types::Secret;
            use ::serde_json::{Value, json};
            use ::tokio::net::TcpListener;
            use ::tokio::sync::watch;
            use ::tokio::task::JoinHandle;
            use ::typed_builder::TypedBuilder;

            use super::store::{CredentialState, credential_routes};

            #[derive(Clone, Debug, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub struct FakeIssuer {
                pub url: String,
                state: Arc<Mutex<IssuerState>>,
                pub credentials: CredentialState,
            }

            // A server has one shutdown sender and one join handle, owned until finish.
            #[derive(Debug)]
            pub struct IssuerGuard {
                stopped: watch::Sender<bool>,
                task: JoinHandle<Result<()>>,
            }

            #[derive(Clone, Debug, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub struct TestSigningKey {
                pub kid: String,
                key: Secret<Vec<u8>>,
                pub jwk: Jwk,
            }

            #[derive(Clone, Debug, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub struct SessionToken {
                pub bearer: Secret<String>,
                pub account: ::uuid::Uuid,
                pub summary: Value,
            }

            impl FakeIssuer {
                pub async fn start() -> Result<(Self, IssuerGuard)> {
                    let listener = TcpListener::bind("127.0.0.1:0").await?;
                    let url = format!("http://{}", listener.local_addr()?);
                    let state = Arc::new(Mutex::new(IssuerState::default()));
                    let credentials = CredentialState::default();
                    let router = Router::new()
                        .route("/jwks", get(read_keys))
                        .with_state(state.clone())
                        .merge(credential_routes(credentials.clone()));
                    let (stopped, receiver) = watch::channel(false);
                    let task = ::tokio::spawn(serve(listener, router, receiver));
                    Ok((
                        Self::builder()
                            .url(url)
                            .state(state)
                            .credentials(credentials)
                            .build(),
                        IssuerGuard { stopped, task },
                    ))
                }

                pub fn config(&self, claims: ClaimsConfig) -> IssuerConfig {
                    IssuerConfig::builder()
                        .issuer(self.url.clone())
                        .jwks_uri(format!("{}/jwks", self.url))
                        .audience("identity-conformance")
                        .claims(claims)
                        .build()
                }

                pub fn publish(&self, keys: &[&TestSigningKey]) {
                    self.state
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .keys = keys.iter().map(|key| key.jwk.clone()).collect();
                }

                pub fn requests(&self) -> usize {
                    self.state
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .requests
                }

                pub fn unavailable(&self, unavailable: bool) {
                    self.state
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .unavailable = unavailable;
                }

                pub async fn issue(
                    &self,
                    key: &TestSigningKey,
                    claims: &Value,
                ) -> Result<Secret<String>> {
                    ::reqwest::Client::new()
                        .post(format!("{}/accounts/identity", self.url))
                        .json(&json!({"subject": claims["sub"]}))
                        .send()
                        .await?
                        .error_for_status()?;
                    key.sign(claims)
                }
            }

            impl IssuerGuard {
                pub async fn finish(self) -> Result<()> {
                    self.stopped.send(true)?;
                    self.task.await?
                }
            }

            impl TestSigningKey {
                pub fn new(kid: &str) -> Result<Self> {
                    let der = EcdsaKeyPair::generate_pkcs8(
                        &ECDSA_P256_SHA256_FIXED_SIGNING,
                        &SystemRandom::new(),
                    )
                    .map_err(|_| anyhow!("could not generate fixture signing key"))?;
                    let key = Secret::from(der.as_ref().to_vec());
                    let mut jwk = Jwk::from_encoding_key(
                        &EncodingKey::from_ec_der(key.expose()),
                        Algorithm::ES256,
                    )?;
                    jwk.common.key_id = Some(kid.to_owned());
                    jwk.common.public_key_use = Some(PublicKeyUse::Signature);
                    Ok(Self::builder().kid(kid).key(key).jwk(jwk).build())
                }

                pub fn sign(&self, claims: &Value) -> Result<Secret<String>> {
                    let mut header = Header::new(Algorithm::ES256);
                    header.kid = Some(self.kid.clone());
                    Ok(Secret::from(encode(
                        &header,
                        claims,
                        &EncodingKey::from_ec_der(self.key.expose()),
                    )?))
                }
            }

            #[derive(Clone, Debug, Default, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            struct IssuerState {
                keys: Vec<Jwk>,
                requests: usize,
                unavailable: bool,
            }

            async fn read_keys(
                State(state): State<Arc<Mutex<IssuerState>>>,
            ) -> Result<Json<Value>, StatusCode> {
                let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
                state.requests += 1;
                if state.unavailable {
                    return Err(StatusCode::SERVICE_UNAVAILABLE);
                }
                Ok(Json(json!({"keys": state.keys})))
            }
        }
        pub use issuer::{FakeIssuer, IssuerGuard, SessionToken, TestSigningKey};
    };
}
