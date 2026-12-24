use std::time::{Duration, SystemTime};

use sea_orm::ConnectionTrait;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SimpleExpr};

/// Ages facts that cannot be created through the API without waiting a day.
pub async fn age_task<C: ConnectionTrait>(
    database: &C,
    matching: SimpleExpr,
) -> anyhow::Result<()> {
    let past: DateTimeUtc = (SystemTime::now() - Duration::from_secs(90_001)).into();
    let expired: DateTimeUtc = (SystemTime::now() - Duration::from_secs(1)).into();
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(Alias::new("state_changed_at"), past.fixed_offset())
                .value(Alias::new("last_holder_write_at"), past.fixed_offset())
                .value(
                    Alias::new("claim_lapses_at"),
                    Expr::case(
                        Expr::col(Alias::new("state")).eq("working"),
                        expired.fixed_offset(),
                    )
                    .finally(Option::<DateTimeWithTimeZone>::None),
                )
                .and_where(matching.clone())
                .to_owned(),
        )
        .await?;
    database
        .execute(
            &Query::update()
                .table(Alias::new("agent_activity"))
                .value(Alias::new("last_called_at"), past.fixed_offset())
                .and_where(
                    Expr::col(Alias::new("agent_id")).in_subquery(
                        Query::select()
                            .column(Alias::new("holder"))
                            .from(Alias::new("space_task"))
                            .and_where(matching)
                            .to_owned(),
                    ),
                )
                .to_owned(),
        )
        .await?;
    Ok(())
}

/// Expires only the selected lease without changing its task's writes or state.
pub async fn expire_claim<C: ConnectionTrait>(
    database: &C,
    matching: SimpleExpr,
    elapsed: Duration,
) -> anyhow::Result<()> {
    let at: DateTimeUtc = (SystemTime::now() - elapsed).into();
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(Alias::new("claim_lapses_at"), at.fixed_offset())
                .and_where(matching)
                .to_owned(),
        )
        .await?;
    Ok(())
}

/// Moves step-up, opener, and session sign-in timestamps back to test 10-minute expiry.
pub async fn age_step_up_windows<C: ConnectionTrait>(
    database: &C,
    elapsed: Duration,
) -> anyhow::Result<()> {
    let at: DateTimeUtc = (SystemTime::now() - elapsed).into();
    for (table, column) in [
        ("space_step_up", "expires_at"),
        ("space_request_opener", "sent_at"),
        ("session", "signed_in_at"),
    ] {
        database
            .execute(
                &Query::update()
                    .table(Alias::new(table))
                    .value(Alias::new(column), at.fixed_offset())
                    .to_owned(),
            )
            .await?;
    }
    Ok(())
}
