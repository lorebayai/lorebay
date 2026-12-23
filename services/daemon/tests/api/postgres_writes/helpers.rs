use std::env;

use futures_util::future::join_all;
use reqwest::{Method, Response};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, TransactionTrait};
use serde_json::Value;
use tokio::task::JoinHandle;

use crate::helpers::{Server, wait_for_postgres_locks};

pub struct Gate {
    database: DatabaseConnection,
    transaction: DatabaseTransaction,
}

impl Gate {
    #[expect(
        clippy::disallowed_methods,
        reason = "SeaQuery has no LOCK TABLE builder; callers supply fixed table identifiers"
    )]
    pub async fn inserts(server: &Server, table: &str) -> Self {
        let gate = Self::new(server).await;
        gate.transaction
            .execute_unprepared(&format!("LOCK TABLE {table} IN SHARE MODE"))
            .await
            .unwrap();
        gate
    }

    pub async fn members(server: &Server, users: &[&str]) -> Self {
        let gate = Self::new(server).await;
        gate.transaction
            .query_all(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("member"))
                    .and_where(
                        Expr::col(Alias::new("account_id")).in_subquery(
                            Query::select()
                                .column(Alias::new("id"))
                                .from(Alias::new("space_person"))
                                .and_where(
                                    Expr::col(Alias::new("username")).is_in(users.iter().copied()),
                                )
                                .to_owned(),
                        ),
                    )
                    .lock(LockType::Update),
            )
            .await
            .unwrap();
        gate
    }

    pub async fn release(self) {
        self.transaction.commit().await.unwrap();
        self.database.close().await.unwrap();
    }

    async fn new(server: &Server) -> Self {
        let database = server.open_database().await;
        let transaction = database.begin().await.unwrap();
        Self {
            database,
            transaction,
        }
    }
}

pub fn postgres() -> bool {
    env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres")
}

pub fn send(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    body: Value,
) -> JoinHandle<Response> {
    let request = server
        .client
        .request(method, format!("{}{path}", server.api_base()))
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    tokio::spawn(async move { request.send().await.unwrap() })
}

pub async fn responses(requests: Vec<JoinHandle<Response>>) -> Vec<Response> {
    join_all(requests)
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect()
}

pub async fn wait(server: &Server, count: usize) {
    let database = server.open_database().await;
    wait_for_postgres_locks(&database, count).await;
    database.close().await.unwrap();
}
