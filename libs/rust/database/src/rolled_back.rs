use std::error::Error;
#[cfg(feature = "postgres")]
use std::iter::successors;

#[cfg(feature = "postgres")]
use sea_orm::{DbErr, RuntimeErr};
#[cfg(feature = "postgres")]
use sqlx::Error as SqlxError;

/// The code of an error for which Postgres rolled the transaction back, so another try repeats nothing.
#[cfg(feature = "postgres")]
pub fn rolled_back_code(error: &(dyn Error + 'static)) -> Option<&'static str> {
    successors(Some(error), |&error| error.source())
        .filter_map(sqlx_error)
        .filter_map(SqlxError::as_database_error)
        .filter_map(|error| error.code())
        .find_map(|code| ROLLED_BACK_CODES.into_iter().find(|known| *known == code))
}

/// Only Postgres has these codes, so a build without it finds none.
#[cfg(not(feature = "postgres"))]
pub fn rolled_back_code(_error: &(dyn Error + 'static)) -> Option<&'static str> {
    None
}

// Postgres's codes for a serialization failure, a deadlock and its transaction time limit.
#[cfg(feature = "postgres")]
const ROLLED_BACK_CODES: [&str; 3] = ["40001", "40P01", "25P04"];

// SeaORM keeps the sqlx error out of `source`, so unwrap its own layers.
#[cfg(feature = "postgres")]
fn sqlx_error<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a SqlxError> {
    let runtime = match error.downcast_ref::<DbErr>() {
        Some(DbErr::Conn(error) | DbErr::Exec(error) | DbErr::Query(error)) => Some(error),
        _ => error.downcast_ref::<RuntimeErr>(),
    };
    match runtime {
        Some(RuntimeErr::SqlxError(error)) => Some(error.as_ref()),
        _ => error.downcast_ref::<SqlxError>(),
    }
}
