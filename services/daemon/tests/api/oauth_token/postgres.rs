use reqwest::StatusCode;
use sea_orm::sea_query::{Alias, LockType, Query};
use sea_orm::{ConnectionTrait, DbBackend, TransactionTrait};

use crate::helpers::{Server, oauth, wait_for_postgres_locks};

use super::{assert_oauth_error, assert_tokens, exchange_form};

#[tokio::test]
async fn exchange_code_refuses_reuse_when_postgres_requests_contend() {
    let server = Server::start().await;
    let database = server.open_database().await;
    if database.get_database_backend() != DbBackend::Postgres {
        database.close().await.unwrap();
        server.stop().await;
        return;
    }
    let agent_client = server.register_client("Contention").await;
    let code = server.approve_code(&agent_client, Some("Contention")).await;
    let transaction = database.begin().await.unwrap();
    transaction
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("oauth_code"))
                .lock(LockType::Update),
        )
        .await
        .unwrap();
    let requests = (0..2)
        .map(|_| {
            let client = server.client.clone();
            let origin = format!("http://{}", server.address);
            let agent_client = agent_client.clone();
            let code = code.clone();
            tokio::spawn(async move {
                client
                    .post(format!("{origin}{}", oauth("/token")))
                    .form(&exchange_form(&agent_client, &code))
                    .send()
                    .await
                    .unwrap()
            })
        })
        .collect::<Vec<_>>();
    let observer = server.open_database().await;
    wait_for_postgres_locks(&observer, 2).await;
    transaction.commit().await.unwrap();
    let mut responses = Vec::new();
    for request in requests {
        responses.push(request.await.unwrap());
    }
    responses.sort_by_key(|response| response.status().as_u16());
    assert_eq!(responses[0].status(), StatusCode::OK);
    let refused = responses.pop().unwrap();
    assert_oauth_error(refused, "invalid_grant").await;
    let tokens = assert_tokens(responses.pop().unwrap()).await;
    assert_eq!(
        server
            .log_out(tokens["access_token"].as_str())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    observer.close().await.unwrap();
    database.close().await.unwrap();
    server.stop().await;
}
