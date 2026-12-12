#[doc(hidden)]
#[macro_export]
macro_rules! __identity_provider {
    () => {
        mod provider {
            use ::std::collections::BTreeMap;
            use ::std::sync::{Arc, Mutex, PoisonError};

            use ::axum::extract::{Path, State};
            use ::axum::http::StatusCode;
            use ::axum::routing::post;
            use ::axum::{Json, Router};
            use ::serde_json::{Value, json};
            use ::typed_builder::TypedBuilder;
            use ::uuid::Uuid;

            #[derive(Clone, Debug, Default, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub(super) struct CredentialState {
                state: Arc<Mutex<ProviderState>>,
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
            }

            async fn credential_request(
                State(state): State<CredentialState>,
                Path(action): Path<String>,
                Json(body): Json<Value>,
            ) -> Result<Json<Value>, StatusCode> {
                let mut state = state.state.lock().unwrap_or_else(PoisonError::into_inner);
                let output = match action.as_str() {
                    "list" => json!({"accounts":state.accounts.values().collect::<Vec<_>>()}),
                    "check" => state
                        .accounts
                        .values()
                        .find(|value| {
                            value["username"] == body["username"]
                                && value["password"] == body["password"]
                        })
                        .cloned()
                        .unwrap_or(json!({"subject": null})),
                    "create" => create_account(&mut state, body),
                    "ensure" => state.accounts.values()
                        .find(|value| value["username"] == body["username"])
                        .cloned()
                        .unwrap_or_else(|| create_account(&mut state, body)),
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

            fn create_account(state: &mut ProviderState, mut body: Value) -> Value {
                let subject = Uuid::now_v7().to_string();
                body["subject"] = json!(subject);
                state.accounts.insert(subject, body.clone());
                body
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
    };
}
