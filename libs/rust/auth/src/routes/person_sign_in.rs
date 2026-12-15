use axum::Json;
use axum::extract::State;

use super::people::OutcomeResponse;
use crate::AuthState;
use crate::caller::PersonAccount;
use crate::domain::person_sign_in;
use crate::problem::AuthProblem;

pub(crate) async fn log_out(
    State(state): State<AuthState>,
    caller: PersonAccount,
) -> Result<Json<OutcomeResponse>, AuthProblem> {
    person_sign_in::log_out(&state, &state.database, caller).await?;
    Ok(Json(OutcomeResponse::builder().outcome("done").build()))
}
