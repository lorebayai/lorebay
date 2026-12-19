use lorebay_core::{
    KnowledgeProposalFilters, NewKnowledgeEntry, PageOptions, PersonRequestContent,
    PersonRequestSource, TenantKind, delete_tenant, list_knowledge_proposals,
    submit_person_request,
};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DbBackend, ExprTrait, Statement};
use serde_json::json;
use uuid::Uuid;

use super::super::helpers::{Fixture, SPACE, TENANT_ID, with_postgres, with_sqlite};

async fn assert_refuses_erased_tenant(fixture: &Fixture) {
    fixture.space().await;
    fixture
        .state
        .run_write(async |write| {
            delete_tenant(write, None, TENANT_ID, TenantKind::Org, &fixture.registry).await
        })
        .await
        .unwrap();
    let error = list_knowledge_proposals(
        &fixture.state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None).unwrap(),
        KnowledgeProposalFilters::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "not_found.generic");
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot toggle SQLite PRAGMA or drop a named Postgres CHECK constraint"
)]
async fn write_oversized_proposal_content(fixture: &Fixture, proposal_id: Uuid, content: String) {
    let update = Query::update()
        .table(Alias::new("space_knowledge_proposal"))
        .value(Alias::new("new_content"), Expr::val(content))
        .and_where(Expr::col(Alias::new("id")).eq(proposal_id))
        .to_owned();
    let backend = fixture.database.get_database_backend();
    if backend == DbBackend::Sqlite {
        fixture
            .database
            .execute_raw(Statement::from_string(
                backend,
                "PRAGMA ignore_check_constraints = ON;",
            ))
            .await
            .unwrap();
        fixture.database.execute(&update).await.unwrap();
        fixture
            .database
            .execute_raw(Statement::from_string(
                backend,
                "PRAGMA ignore_check_constraints = OFF;",
            ))
            .await
            .unwrap();
    } else {
        fixture
            .database
            .execute_raw(Statement::from_string(
                backend,
                "ALTER TABLE space_knowledge_proposal DROP CONSTRAINT space_knowledge_proposal_new_content_check;",
            ))
            .await
            .unwrap();
        fixture.database.execute(&update).await.unwrap();
    }
}

async fn assert_too_large_budgets(fixture: &Fixture) {
    fixture.space().await;
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.person,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Large".to_owned(),
                        None,
                        "Summary".to_owned(),
                        "Initial".to_owned(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    let proposal_id = Uuid::parse_str(&submitted.proposal_ids[0]).unwrap();
    write_oversized_proposal_content(fixture, proposal_id, "a".repeat(100_001)).await;
    let page = list_knowledge_proposals(
        &fixture.state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None).unwrap(),
        KnowledgeProposalFilters::default(),
    )
    .await
    .unwrap();
    let review = serde_json::to_value(&page.page.items[0].proposals[0]).unwrap();
    assert_eq!(
        review["change"]["entry"]["body"],
        json!({"too_large": {"size": 100_001, "budget": 50_000}})
    );
    assert_eq!(
        review["change"]["difference"],
        json!({"too_large": {"size": 100_001, "budget": 100_000}})
    );
    assert_eq!(review["viewed"], false);
    assert_eq!(
        page.page.items[0].viewed_count.as_deref(),
        Some("0 of 1 viewed")
    );
}

#[tokio::test]
async fn list_knowledge_proposals_refuses_erased_tenant_sqlite() {
    with_sqlite(async |fixture, _| assert_refuses_erased_tenant(fixture).await).await;
}

#[tokio::test]
async fn list_knowledge_proposals_refuses_erased_tenant_postgres() {
    with_postgres(async |fixture| assert_refuses_erased_tenant(fixture).await).await;
}

#[tokio::test]
async fn list_knowledge_proposals_enforces_too_large_budgets_sqlite() {
    with_sqlite(async |fixture, _| assert_too_large_budgets(fixture).await).await;
}

#[tokio::test]
async fn list_knowledge_proposals_enforces_too_large_budgets_postgres() {
    with_postgres(async |fixture| assert_too_large_budgets(fixture).await).await;
}
