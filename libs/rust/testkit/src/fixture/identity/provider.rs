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
                refuse_next: BTreeMap<String, String>,
            }

            type ProviderError = (StatusCode, Json<Value>);

            async fn credential_request(
                State(state): State<CredentialState>,
                Path(action): Path<String>,
                Json(body): Json<Value>,
            ) -> Result<Json<Value>, ProviderError> {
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
                    "delete" => {
                        state
                            .accounts
                            .remove(required_str(&body, "subject")?);
                        json!({})
                    }
                    "refuse_next" => {
                        let subject = required_str(&body, "subject")?;
                        let refusal = required_str(&body, "refusal")?;
                        state.refuse_next.insert(subject.to_owned(), refusal.to_owned());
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
            ) -> Result<Value, ProviderError> {
                let subject = required_str(body, "subject")?;
                let value = state
                    .accounts
                    .get(subject)
                    .ok_or_else(|| status_error(StatusCode::UNAUTHORIZED))?;
                if action == "identity" {
                    return Ok(value.clone());
                }
                if action == "link_identity" {
                    return link_identity(state, subject, body);
                }
                if !matches!(action, "change_email" | "set_password") {
                    return Err(status_error(StatusCode::NOT_FOUND));
                }
                let key = body["key"].as_str();
                if let Some(key) = key
                    && value["applied_key"][action].as_str() == Some(key)
                {
                    return Ok(value.clone());
                }
                let refusal = state.refuse_next.remove(subject);
                if refusal.as_deref() == Some("platform_failure") {
                    return Err(refusal_error(
                        StatusCode::BAD_GATEWAY,
                        "platform_failure",
                        None,
                    ));
                }
                if refusal.as_deref() == Some("provider_sign_in_required") {
                    return Err(refusal_error(
                        StatusCode::FORBIDDEN,
                        "provider_sign_in_required",
                        None,
                    ));
                }
                validate_credential_update(state, action, subject, value, body)?;
                let value = state
                    .accounts
                    .get_mut(subject)
                    .ok_or_else(|| status_error(StatusCode::UNAUTHORIZED))?;
                apply_credential_update(value, action, body, key);
                if refusal.as_deref() == Some("lost_answer") {
                    return Err(status_error(StatusCode::INTERNAL_SERVER_ERROR));
                }
                Ok(value.clone())
            }

            fn validate_credential_update(
                state: &ProviderState,
                action: &str,
                subject: &str,
                current: &Value,
                body: &Value,
            ) -> Result<(), ProviderError> {
                if action == "set_password" {
                    let password = required_str(body, "password")?;
                    if current["password"].as_str() == Some(password) {
                        return Err(refusal_error(
                            StatusCode::CONFLICT,
                            "password_unchanged",
                            None,
                        ));
                    }
                    if password.chars().count() < 12 {
                        return Err(refusal_error(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "password_rule",
                            Some("Use at least 12 characters."),
                        ));
                    }
                } else {
                    let email = required_str(body, "email")?;
                    let taken = state.accounts.iter().any(|(other_subject, other)| {
                        other_subject != subject
                            && other["email"]
                                .as_str()
                                .is_some_and(|existing| existing.eq_ignore_ascii_case(email))
                    });
                    if taken {
                        return Err(refusal_error(
                            StatusCode::CONFLICT,
                            "email_unavailable",
                            None,
                        ));
                    }
                }
                Ok(())
            }

            fn apply_credential_update(
                value: &mut Value,
                action: &str,
                body: &Value,
                key: Option<&str>,
            ) {
                match action {
                    "change_email" => {
                        let previous = value["email"].clone();
                        value["previous_email"] = previous;
                        value["email"] = body["email"].clone();
                    }
                    "set_password" => value["password"] = body["password"].clone(),
                    _ => {}
                }
                if let Some(key) = key {
                    if !value["applied_key"].is_object() {
                        value["applied_key"] = json!({});
                    }
                    if let Some(applied) = value["applied_key"].as_object_mut() {
                        applied.insert(action.to_owned(), json!(key));
                    }
                }
            }

            fn link_identity(
                state: &mut ProviderState,
                subject: &str,
                body: &Value,
            ) -> Result<Value, ProviderError> {
                let provider = required_str(body, "provider")?.to_owned();
                let address = required_str(body, "address")?.to_owned();
                let identity = json!({
                    "id": Uuid::now_v7().to_string(),
                    "provider": provider,
                    "address": address,
                    "linked_at": "2026-11-02T09:16:00.000Z",
                });
                let value = state
                    .accounts
                    .get_mut(subject)
                    .ok_or_else(|| status_error(StatusCode::UNAUTHORIZED))?;
                if !value["identities"].is_array() {
                    value["identities"] = json!([]);
                }
                if let Some(identities) = value["identities"].as_array_mut() {
                    identities.push(identity.clone());
                }
                Ok(identity)
            }

            fn required_str<'a>(body: &'a Value, field: &str) -> Result<&'a str, ProviderError> {
                body[field]
                    .as_str()
                    .ok_or_else(|| status_error(StatusCode::BAD_REQUEST))
            }

            fn status_error(status: StatusCode) -> ProviderError {
                (status, Json(json!({})))
            }

            fn refusal_error(status: StatusCode, refusal: &str, sentence: Option<&str>) -> ProviderError {
                let mut body = json!({"refusal": refusal});
                if let Some(sentence) = sentence {
                    body["sentence"] = json!(sentence);
                }
                (status, Json(body))
            }
        }
    };
}
