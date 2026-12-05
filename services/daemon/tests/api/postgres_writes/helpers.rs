use std::env;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::DateTime;
use uuid::Uuid;

use futures_util::future::join_all;
use reqwest::{Method, Response};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, TransactionTrait};
use serde_json::Value;
use tokio::task::JoinHandle;
use tokio::task::yield_now;
use tokio::time::timeout;

use crate::helpers::{Server, TEST_TIMEOUT, wait_for_postgres_locks};

pub struct Gate {
    database: DatabaseConnection,
    transaction: DatabaseTransaction,
}

impl Gate {
    #[expect(
        clippy::disallowed_methods,
        reason = "SeaQuery has no trigger builder for pausing an uncommitted authorization code"
    )]
    pub async fn authorization(server: &Server) -> Self {
        let database = server.open_database().await;
        database
            .execute_unprepared(
                "CREATE FUNCTION hold_authorization_code() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN PERFORM pg_advisory_xact_lock(284303); RETURN NEW; END $$;
             CREATE TRIGGER hold_authorization_code BEFORE INSERT ON oauth_code
             FOR EACH ROW EXECUTE FUNCTION hold_authorization_code()",
            )
            .await
            .unwrap();
        let transaction = database.begin().await.unwrap();
        transaction
            .query_one(
                Query::select()
                    .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(284303_i64)),
            )
            .await
            .unwrap();
        Self {
            database,
            transaction,
        }
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "SeaQuery has no statement trigger builder for pausing cleanup before it locks clients"
    )]
    pub async fn credential_cleanup(server: &Server) -> Self {
        let database = server.open_database().await;
        database
            .execute_unprepared(
                "CREATE FUNCTION hold_credential_cleanup() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN PERFORM pg_advisory_xact_lock(284304); RETURN NULL; END $$;
             CREATE TRIGGER hold_credential_cleanup BEFORE DELETE ON refresh_token_history
             FOR EACH STATEMENT EXECUTE FUNCTION hold_credential_cleanup()",
            )
            .await
            .unwrap();
        let transaction = database.begin().await.unwrap();
        transaction
            .query_one(
                Query::select()
                    .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(284304_i64)),
            )
            .await
            .unwrap();
        Self {
            database,
            transaction,
        }
    }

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
        .request(method, format!("http://{}{path}", server.address))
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

pub async fn expire_client(server: &Server, client: &str) {
    let database = server.open_database().await;
    database
        .execute(
            Query::update()
                .table(Alias::new("oauth_client"))
                .value(
                    Alias::new("created_at"),
                    DateTime::from_timestamp(0, 0).unwrap().fixed_offset(),
                )
                .and_where(
                    Expr::col(Alias::new("client_id"))
                        .eq(Uuid::from_slice(&URL_SAFE_NO_PAD.decode(client).unwrap()).unwrap()),
                ),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}

pub async fn wait_for_cleanup(server: &Server) {
    let database = server.open_database().await;
    timeout(TEST_TIMEOUT, async {
        loop {
            let waiting = database
                .query_all(
                    Query::select()
                        .column(Alias::new("pid"))
                        .from(Alias::new("pg_stat_activity"))
                        .and_where(
                            Expr::col(Alias::new("datname"))
                                .eq(Func::cust(Alias::new("current_database"))),
                        )
                        .and_where(Expr::col(Alias::new("wait_event_type")).eq("Lock"))
                        .and_where(Expr::col(Alias::new("wait_event")).eq("transactionid"))
                        .and_where(Expr::col(Alias::new("query")).like("%\"oauth_client\"%")),
                )
                .await
                .unwrap();
            if waiting.len() == 1 {
                break;
            }
            yield_now().await;
        }
    })
    .await
    .unwrap();
    database.close().await.unwrap();
}
