use std::error::Error as StdError;
use std::iter::successors;

use sea_orm::RuntimeErr;

pub fn assert_sqlite_busy(error: &(dyn StdError + 'static)) {
    let error = successors(Some(error), |error| (*error).source())
        .find_map(|error| error.downcast_ref::<RuntimeErr>())
        .expect("expected a database contention error");
    let RuntimeErr::SqlxError(driver) = error else {
        panic!("expected a SQLite driver error: {error}");
    };
    assert_eq!(
        driver
            .as_database_error()
            .and_then(|error| error.code())
            .as_deref(),
        Some("5")
    );
}
