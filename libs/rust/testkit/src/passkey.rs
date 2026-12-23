use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use uuid::Uuid;

/// Makes a session Lorebay issued a passkey one, which no interface creates.
pub async fn mark_passkey_session<C: ConnectionTrait>(
    database: &C,
    session: Uuid,
) -> anyhow::Result<()> {
    let update = Query::update()
        .table(Alias::new("session"))
        .value(Alias::new("method"), "passkey")
        .and_where(Expr::col(Alias::new("id")).eq(session))
        .to_owned();
    database.execute(&update).await?;
    Ok(())
}
