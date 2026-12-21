use lorebay_http::{ApiTime, server_internal};

use crate::problems::ApiProblem;

/// Converts stored milliseconds since the epoch; a value no RFC 3339 time holds is a server fault.
pub(crate) fn api_time(millis: i64) -> Result<ApiTime, ApiProblem> {
    ApiTime::from_millis(millis).ok_or_else(|| {
        tracing::error!(millis, "stored time is out of range");
        ApiProblem::from(server_internal())
    })
}

pub(crate) fn optional_time(millis: Option<i64>) -> Result<Option<ApiTime>, ApiProblem> {
    millis.map(api_time).transpose()
}
