use axum::Router;
use axum::extract::FromRef;

use crate::NotificationsState;

pub fn routes<S>() -> Router<S>
where
    NotificationsState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    // TODO(#355): serve the Inbox, notification and preference routes.
    Router::new()
}
