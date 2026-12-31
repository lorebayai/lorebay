use lorebay_core::{
    Caller, EraseKnowledgeInput, KnowledgeError, KnowledgeFilters, SpaceRole, add_pin,
    erase_knowledge, list_knowledge, list_knowledge_rules, list_knowledge_versions, list_pins,
    read_knowledge_entry,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use uuid::Uuid;

use super::files::attach;
use super::{create, mark_rule, target};
use crate::helpers::{Fixture, SPACE, page, with_postgres, with_sqlite};
use crate::person_requests::writes::{member, person};

#[tokio::test]
async fn erase_knowledge_removes_entry_history_rules_and_pins() {
    with_sqlite(async |f, _| removes_entry(f).await).await;
    with_postgres(removes_entry).await;
}

async fn removes_entry(f: &Fixture) {
    f.space().await;
    let entry = create(&f.state, &f.person, "Guide", "Summary", "Private text")
        .await
        .unwrap();
    let rule = mark_rule(&f.state, &f.person, "K-1").await.unwrap();
    let attachment = attach(
        f,
        f.person.clone(),
        (&entry.id, rule.entry.version.unwrap()),
    )
    .await;
    f.state
        .run_write(async |w| add_pin(w, &f.person, SPACE, ("K-1", None), None).await)
        .await
        .unwrap();
    erase(f, &f.person, true, Some("Guide")).await.unwrap();
    let file_id = attachment.file.unwrap().id.parse::<Uuid>().unwrap();
    assert_attachment_rows_erased(&f.database, file_id).await;
    assert!(matches!(
        read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap()).await,
        Err(KnowledgeError::NotFound)
    ));
    assert!(matches!(
        list_knowledge_versions(&f.state, &f.person, SPACE, target().unwrap(), page()).await,
        Err(KnowledgeError::NotFound)
    ));
    for keyword in [None, Some("Private".into())] {
        let entries = list_knowledge(
            &f.state,
            &f.person,
            SPACE,
            page(),
            KnowledgeFilters::new(None, keyword).unwrap(),
        )
        .await
        .unwrap();
        assert!(entries.items.is_empty());
    }
    assert!(
        list_knowledge_rules(&f.state, &f.person, SPACE, page())
            .await
            .unwrap()
            .page
            .items
            .is_empty()
    );
    assert!(
        list_pins(&f.state, &f.person, SPACE, None, page())
            .await
            .unwrap()
            .items
            .is_empty()
    );
}

async fn assert_attachment_rows_erased(database: &impl ConnectionTrait, file_id: Uuid) {
    for (table, column) in [
        ("space_agent_file", "id"),
        ("space_agent_file_version", "file_id"),
    ] {
        let row = Query::select()
            .column(Alias::new("id"))
            .from(Alias::new(table))
            .and_where(Expr::col(Alias::new(column)).eq(file_id))
            .to_owned();
        assert!(database.query_one(&row).await.unwrap().is_none());
    }
}

#[tokio::test]
async fn erase_knowledge_requires_owner_and_exact_name_without_changing_entry() {
    with_sqlite(async |f, _| refuses_unsafe_erasure(f).await).await;
    with_postgres(refuses_unsafe_erasure).await;
}

async fn refuses_unsafe_erasure(f: &Fixture) {
    f.space().await;
    create(&f.state, &f.person, "Guide", "Summary", "Private text")
        .await
        .unwrap();
    let before = read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap())
        .await
        .unwrap();
    for (name, role) in [
        ("admin", SpaceRole::Admin),
        ("editor", SpaceRole::Contributor),
        ("reader", SpaceRole::Viewer),
    ] {
        let caller = person(f, name).await.unwrap();
        member(f, name, role).await.unwrap();
        let error = erase(f, &caller, true, Some("Guide")).await.unwrap_err();
        assert_eq!(error.code(), "access.role_not_allowed");
        assert_unchanged(f, &before).await;
    }
    let error = erase(f, &f.person, true, Some("guide")).await.unwrap_err();
    assert_eq!(error.code(), "knowledge.confirm_mismatch");
    assert_unchanged(f, &before).await;
    let error = erase(f, &f.person, false, None).await.unwrap_err();
    let KnowledgeError::EraseConfirm(preview) = error else {
        panic!("Expected erasure preview: {error:?}");
    };
    assert_eq!((preview.versions, preview.proposals), (1, 0));
    assert!(
        preview
            .words()
            .iter()
            .any(|w| w.english().contains("can't be recalled"))
    );
    assert_unchanged(f, &before).await;
    let error = erase(f, &f.agent, true, Some("Guide")).await.unwrap_err();
    assert_eq!(error.code(), "caller.person_only");
    assert_unchanged(f, &before).await;
}

async fn assert_unchanged(f: &Fixture, before: &lorebay_core::KnowledgeEntry) {
    let after = read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(after).unwrap(),
        serde_json::to_value(before).unwrap()
    );
}

async fn erase(
    f: &Fixture,
    caller: &Caller,
    confirm: bool,
    name: Option<&str>,
) -> Result<uuid::Uuid, KnowledgeError> {
    f.state
        .run_write(async |w| {
            erase_knowledge(
                w,
                caller,
                SPACE,
                EraseKnowledgeInput {
                    version: None,
                    target: Some(target().unwrap()),
                    proposal: None,
                    confirm,
                    name: name.map(str::to_owned),
                },
            )
            .await
            .map(|result| result.entry_id)
        })
        .await
}
