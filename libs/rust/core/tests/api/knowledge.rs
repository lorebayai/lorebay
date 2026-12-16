use lorebay_core::{
    Caller, KnowledgeChanges, KnowledgeEntry, KnowledgeError, KnowledgeFilters,
    KnowledgeInputError, KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry,
    VersionedKnowledgeTarget, WriteOperation, change_knowledge_entry, create_knowledge_entry,
    list_knowledge, read_knowledge_entry,
};
use tokio::sync::mpsc;

use super::helpers::{
    Gates, Pause, Records, SPACE, assert_record_refs, next_pid, page, with_postgres,
};

#[tokio::test]
async fn rule_knowledge_keeps_combined_limit_when_marks_race() {
    with_postgres(async |fixture| {
        fixture.space().await;
        for path in ["First", "Second"] {
            create(
                &fixture.state,
                &fixture.person,
                path,
                "Rule",
                &"界".repeat(6000),
            )
            .await
            .unwrap();
        }
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let marking = tokio::spawn(async move { mark_rule(&first, &person, "K-1").await });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let concurrent = tokio::spawn(async move { mark_rule(&second, &person, "K-2").await });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(marking.await.unwrap().unwrap().rules_after.share, 60);
        assert_eq!(
            concurrent.await.unwrap().unwrap_err().code(),
            "knowledge.rules_limit_reached"
        );
        for (key, rule) in [("K-1", true), ("K-2", false)] {
            let entry = read_knowledge_entry(
                &fixture.state,
                &fixture.person,
                SPACE,
                KnowledgeTarget::from_reference(key.to_owned()).unwrap(),
            )
            .await
            .unwrap();
            assert_eq!(entry.rule, rule);
        }
        assert_rule_change_record(&records).unwrap();
    })
    .await;
}

fn assert_rule_change_record(records: &Records) -> anyhow::Result<()> {
    let records = records.lock().map_err(|error| anyhow::anyhow!("{error}"))?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].len(), 1);
    let record = &records[0][0];
    assert_eq!(record.operation, WriteOperation::RuleKnowledge);
    assert_eq!(
        serde_json::json!(record.metadata),
        serde_json::json!({"before":{"rule":false},"after":{"rule":true}})
    );
    Ok(())
}

async fn mark_rule(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
) -> Result<lorebay_core::KnowledgeRuleChange, KnowledgeError> {
    let KnowledgeWriteOutcome::Direct(change) = state
        .run_write(async |write| {
            lorebay_core::rule_knowledge(
                write,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(key.to_owned())?, 1)?,
                true,
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct rule change").into());
    };
    Ok(change)
}

#[tokio::test]
async fn create_knowledge_entry_keeps_one_entry_when_one_name_is_created_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let creation =
            tokio::spawn(async move { create(&first, &person, "Guide", "First", "Content").await });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let duplicate =
            tokio::spawn(
                async move { create(&second, &person, "guide", "Second", "Content").await },
            );
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(creation.await.unwrap().unwrap().key, "K-1");
        assert_eq!(
            duplicate.await.unwrap().unwrap_err().code(),
            "knowledge.name_taken"
        );
        let listed = list_knowledge(
            &fixture.state,
            &fixture.person,
            SPACE,
            page(),
            KnowledgeFilters::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(listed.items.len(), 1);
        assert_eq!(listed.items[0].summary.as_deref(), Some("First"));
        assert_eq!(
            records.lock().unwrap()[0][0].operation,
            WriteOperation::CreateKnowledgeEntry
        );
        assert_record_refs(&records, &fixture.person.tenant_id, "knowledge");
    })
    .await;
}

#[tokio::test]
async fn change_knowledge_entry_numbers_versions_consecutively_when_changed_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        create(&fixture.state, &fixture.person, "Guide", "Initial", "Keep")
            .await
            .unwrap();
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let changing =
            tokio::spawn(async move { change(&first, &person, None, Some("First"), 1).await });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let concurrent =
            tokio::spawn(async move { change(&second, &person, Some("Latest"), None, 2).await });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(changing.await.unwrap().unwrap().version, Some(2));
        let changed = concurrent.await.unwrap().unwrap();
        assert_eq!(changed.version, Some(3));
        assert_eq!(changed.summary.as_deref(), Some("First"));
        assert_eq!(changed.content.as_deref(), Some("Latest"));
        let read = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target().unwrap())
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(read).unwrap(),
            serde_json::to_value(changed).unwrap()
        );
        assert_eq!(
            records.lock().unwrap()[0][0].operation,
            WriteOperation::ChangeKnowledgeEntry
        );
        assert_record_refs(&records, &fixture.person.tenant_id, "knowledge");
    })
    .await;
}

#[tokio::test]
async fn list_knowledge_matches_keyword_when_ascii_case_differs() {
    let invalid = KnowledgeFilters::new(None, Some("Bad\0keyword".to_owned()));
    assert!(matches!(invalid, Err(KnowledgeError::InvalidFilter)));
    with_postgres(async |fixture| {
        fixture.space().await;
        create(
            &fixture.state,
            &fixture.person,
            "BUILD A%_B\\ \u{00C4}",
            "First",
            "Body",
        )
        .await
        .unwrap();
        create(
            &fixture.state,
            &fixture.person,
            "Other",
            "BUILD AxxB/ \u{00E4}",
            "Body",
        )
        .await
        .unwrap();
        create(
            &fixture.state,
            &fixture.person,
            "Third",
            "Summary",
            "BUILD content",
        )
        .await
        .unwrap();
        for (keyword, expected) in [
            ("build", vec!["K-1", "K-2", "K-3"]),
            ("a%_b\\", vec!["K-1"]),
            ("%", vec!["K-1"]),
            ("_", vec!["K-1"]),
            ("\\", vec!["K-1"]),
            ("\u{00C4}", vec!["K-1"]),
            ("\u{00E4}", vec!["K-2"]),
        ] {
            let listed = list_knowledge(
                &fixture.state,
                &fixture.person,
                SPACE,
                page(),
                KnowledgeFilters::new(None, Some(keyword.to_owned())).unwrap(),
            )
            .await
            .unwrap();
            let mut keys: Vec<_> = listed
                .items
                .into_iter()
                .map(|item| item.key.unwrap())
                .collect();
            keys.sort();
            assert_eq!(keys, expected);
        }
    })
    .await;
}

async fn create(
    state: &LibraryState,
    caller: &Caller,
    name: &str,
    summary: &str,
    content: &str,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let KnowledgeWriteOutcome::Direct(written) = state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                caller,
                SPACE,
                NewKnowledgeEntry::new(
                    name.to_owned(),
                    None,
                    summary.to_owned(),
                    content.to_owned(),
                )?,
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct knowledge entry").into());
    };
    Ok(written.entry)
}

async fn change(
    state: &LibraryState,
    caller: &Caller,
    content: Option<&str>,
    summary: Option<&str>,
    version: i64,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let changes = KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        summary.map(str::to_owned),
        content.map(str::to_owned),
        None,
    )?;
    let KnowledgeWriteOutcome::Direct(written) = state
        .run_write(async |write| {
            change_knowledge_entry(
                write,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(target()?, version)?,
                changes,
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct knowledge entry").into());
    };
    Ok(written.entry)
}

fn target() -> Result<KnowledgeTarget, KnowledgeInputError> {
    KnowledgeTarget::new(None, Some("K-1".to_owned()))
}
