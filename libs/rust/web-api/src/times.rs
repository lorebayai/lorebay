use lorebay_http::{ApiTime, record_server_error, server_internal};

use crate::problems::ApiProblem;

/// Converts stored milliseconds since the epoch; a value no RFC 3339 time holds is a server fault.
pub(crate) fn api_time(millis: i64) -> Result<ApiTime, ApiProblem> {
    ApiTime::from_millis(millis).ok_or_else(|| {
        record_server_error("stored time is out of range", millis);
        ApiProblem::from(server_internal())
    })
}

pub(crate) fn optional_time(millis: Option<i64>) -> Result<Option<ApiTime>, ApiProblem> {
    millis.map(api_time).transpose()
}
