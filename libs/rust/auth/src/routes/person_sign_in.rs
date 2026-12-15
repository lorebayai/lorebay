use axum::Json;
use axum::extract::State;
use lorebay_http::IdempotencyKey;
use lorebay_problem::ProblemDocument;

use super::people::OutcomeResponse;
use crate::AuthState;
use crate::caller::PersonAccount;
use crate::domain::person_sign_in;
use crate::problem::AuthProblem;

#[utoipa::path(delete,path="/v1/sign-in",operation_id="log_out",responses(
    (status=200,body=OutcomeResponse),
    (status=401,description="auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended",body=ProblemDocument),
    (status=422,description="idempotency.key_reused; idempotency.key_expired; validation.failed",body=ProblemDocument),
    (status=503,description="idempotency.in_progress; server.timeout",body=ProblemDocument,headers(("Retry-After"=u64,description="Seconds before retrying")))
))]
pub(crate) async fn log_out(
    State(state): State<AuthState>,
    caller: PersonAccount,
    key: Option<IdempotencyKey>,
) -> Result<Json<OutcomeResponse>, AuthProblem> {
    person_sign_in::log_out(&state, &state.database, caller, key).await?;
    Ok(Json(OutcomeResponse::builder().outcome("done").build()))
}
