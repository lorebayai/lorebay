use std::sync::Arc;

use lorebay_core::{
    ActorChannel, AgentIdentity, Caller, KnowledgeTarget, LinkAddress, NewAgentFileLink,
    NewKnowledgeEntry, NewSpace, PersonRequestContent, PersonRequestRejection, PersonRequestSource,
    RemovalConfirmation, SearchError, SearchKind, SearchQuery, SearchResults, SpaceAccessError,
    SpaceVisibility, TaskChanges, TenantDetails, TenantKind, VersionedKnowledgeTarget,
    archive_space, change_task, change_tenant, create_knowledge_entry, create_space,
    delete_knowledge_entry, delete_space, delete_task, link_agent_file, read_person_request,
    reject_person_request, remove_space_member, search_records, submit_person_requests,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, TestCallerResolver, new_task_in_space, org_member, target,
    title, with_postgres, with_sqlite,
};

#[tokio::test]
async fn search_records_puts_the_current_spaces_exact_key_first() {
    both(assert_key_order).await;
}

#[tokio::test]
async fn search_records_narrows_by_old_namespace_slug() {
    both(assert_old_namespace_slug).await;
}

#[tokio::test]
async fn search_records_narrows_by_namespace_id() {
    both(assert_namespace_id).await;
}

#[tokio::test]
async fn search_records_finds_part_of_a_name_in_any_script() {
    both(assert_scripts).await;
}

#[tokio::test]
async fn search_records_ranks_a_whole_name_then_a_prefix_then_a_word_start() {
    both(assert_ranks).await;
}

#[tokio::test]
async fn search_records_finds_a_misspelled_name() {
    both(assert_misspelled).await;
}

#[tokio::test]
async fn search_records_does_not_find_a_proposed_entry() {
    both(assert_proposed_not_found).await;
}

#[tokio::test]
async fn search_records_leaves_out_spaces_the_caller_cannot_open() {
    both(assert_unjoined_spaces).await;
}

#[tokio::test]
async fn search_records_hides_a_space_and_its_records_from_a_removed_person() {
    both(assert_removed_person).await;
}

#[tokio::test]
async fn search_records_finds_nothing_in_a_deleted_space_before_its_purge() {
    both(assert_deleted_space).await;
}

#[tokio::test]
async fn search_records_leaves_out_what_the_host_policy_refuses() {
    both(assert_policy_refusal).await;
}

#[tokio::test]
async fn search_records_limits_an_agent_to_its_sponsors_spaces() {
    both(assert_agent_spaces).await;
}

#[tokio::test]
async fn a_tasks_stored_name_follows_its_rename_and_deletion() {
    with_postgres(assert_task_followed).await;
    with_sqlite(async |fixture, _| assert_task_followed(fixture).await).await;
}

#[tokio::test]
async fn removing_knowledge_deletes_its_stored_name() {
    with_postgres(assert_knowledge_removed).await;
    with_sqlite(async |fixture, _| assert_knowledge_removed(fixture).await).await;
}

#[tokio::test]
async fn a_declined_create_proposal_leaves_no_stored_name() {
    with_postgres(assert_proposal_declined).await;
    with_sqlite(async |fixture, _| assert_proposal_declined(fixture).await).await;
}

async fn both(run: impl AsyncFn(&Fixture)) {
    with_postgres(&run).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

async fn assert_key_order(fixture: &Fixture) {
    fixture.space().await;
    add_space(fixture, &fixture.person, "Ops", SpaceVisibility::Open).await;
    fixture.task("Refunds batch").await;
    task_in(fixture, "ops", "Vendor refunds").await;
    let person = &fixture.person;
    assert_eq!(
        found(fixture, person, "t1", Some("ops")).await,
        ["Task Vendor refunds @ops", "Task Refunds batch @team"]
    );
    assert_eq!(
        found(fixture, person, "T-1", Some(SPACE)).await,
        ["Task Refunds batch @team", "Task Vendor refunds @ops"]
    );
    for narrowed in ["ops#T-1", "team/ops#T 1"] {
        assert_eq!(
            found(fixture, person, narrowed, None).await,
            ["Task Vendor refunds @ops"],
            "{narrowed}"
        );
    }
    assert!(
        found(fixture, person, "other/ops#T-1", None)
            .await
            .is_empty()
    );
}

async fn assert_old_namespace_slug(fixture: &Fixture) {
    fixture.space().await;
    fixture.task("Refunds batch").await;
    let tenant = &fixture.person.tenant_id;
    fixture
        .state
        .run_write(async |write| {
            let slug = "acme".to_owned().try_into().unwrap();
            let details = TenantDetails::new("Team".to_owned(), slug).unwrap();
            change_tenant(write, None, tenant, details, TenantKind::Org).await
        })
        .await
        .unwrap();
    assert_eq!(
        found(fixture, &fixture.person, "team/team#T-1", None).await,
        ["Task Refunds batch @team"]
    );
}

async fn assert_namespace_id(fixture: &Fixture) {
    fixture.space().await;
    fixture.task("Refunds batch").await;
    let narrowed = format!("{}/team#T-1", fixture.person.tenant_id);
    assert_eq!(
        found(fixture, &fixture.person, &narrowed, None).await,
        ["Task Refunds batch @team"]
    );
}

async fn assert_scripts(fixture: &Fixture) {
    fixture.space().await;
    let names = [
        "שָׁלוֹם עולם",
        "مَرْحَبًا بكم",
        "می\u{200c}روم",
        "\u{9000}\u{6B3E}\u{6D41}\u{7A0B}",
        "\u{6771}\u{4EAC}\u{306E}\u{8ACB}\u{6C42}",
        "\u{30AC}\u{30B9}\u{306E}\u{624B}\u{914D}",
        "\u{C11C}\u{C6B8} \u{CD9C}\u{C7A5}",
        "Łódź Ærø",
    ];
    let mut tasks = Vec::new();
    for name in names {
        tasks.push(fixture.task(name).await);
    }
    for (typed, name) in [
        ("שלום", names[0]),
        ("مرحبا", names[1]),
        ("میروم", names[2]),
        ("退款", names[3]),
        ("款", names[3]),
        ("\u{6771}\u{4EAC}", names[4]),
        ("\u{6771}", names[4]),
        ("\u{4EAC}", names[4]),
        ("\u{FF76}\u{FF9E}", names[5]),
        ("\u{C11C}\u{C6B8}", names[6]),
        ("\u{C11C}", names[6]),
        ("\u{1109}\u{1165}", names[6]),
        ("lodz", names[7]),
        // Two letters off without the fold, more than typo tolerance forgives.
        ("aero", names[7]),
    ] {
        assert_eq!(
            found(fixture, &fixture.person, typed, None).await,
            [format!("Task {name} @team")],
            "{typed}"
        );
    }
    fixture
        .state
        .run_write(async |write| {
            let link = NewAgentFileLink::builder()
                .address(LinkAddress::try_from("https://example.com/notes".to_owned()).unwrap())
                .build();
            link_agent_file(write, &fixture.agent, target(&tasks[0]), link).await
        })
        .await
        .unwrap();
    let results = search(fixture, &fixture.person, "example", None).await;
    assert_eq!(results.groups[0].kind, SearchKind::File);
    assert_eq!(results.groups[0].items[0].key.as_deref(), Some("F-1"));
}

async fn assert_ranks(fixture: &Fixture) {
    fixture.space().await;
    for name in ["Prerefund", "Alpha refund", "Refund batch", "Refund"] {
        fixture.task(name).await;
    }
    assert_eq!(
        found(fixture, &fixture.person, "refund", None).await,
        [
            "Task Refund @team",
            "Task Refund batch @team",
            "Task Alpha refund @team",
            "Task Prerefund @team",
        ]
    );
}

async fn assert_misspelled(fixture: &Fixture) {
    fixture.space().await;
    fixture.task("Vendor refunds").await;
    fixture.task("Payroll").await;
    fixture.task("Invoice 1235").await;
    assert!(
        found(fixture, &fixture.person, "invoice 1234", None)
            .await
            .is_empty()
    );
    for typed in ["refnuds", "vendr refunds"] {
        assert_eq!(
            found(fixture, &fixture.person, typed, None).await,
            ["Task Vendor refunds @team"],
            "{typed}"
        );
    }
}

async fn assert_proposed_not_found(fixture: &Fixture) {
    fixture.space().await;
    let content = PersonRequestContent::Create {
        entry: guide(),
        rationale: Some("Improve the guide".to_owned()),
    };
    fixture
        .state
        .run_write(async |write| {
            let source = PersonRequestSource::Space(SPACE);
            submit_person_requests(write, &fixture.agent, source, vec![content]).await
        })
        .await
        .unwrap();
    for typed in ["guide", "K-1"] {
        assert!(
            found(fixture, &fixture.person, typed, None)
                .await
                .is_empty(),
            "{typed}"
        );
    }
    let request = search(fixture, &fixture.person, "R-1", None).await;
    assert_eq!(request.groups[0].kind, SearchKind::Request);
    assert_eq!(request.groups[0].items[0].key.as_deref(), Some("R-1"));
    let link = request.groups[0].items[0].short_link.as_deref();
    assert!(link.is_some_and(|link| link.contains("/r/")), "{link:?}");
}

async fn assert_unjoined_spaces(fixture: &Fixture) {
    fixture.space().await;
    add_space(fixture, &fixture.person, "Secret", SpaceVisibility::Private).await;
    fixture.task("Refunds").await;
    task_in(fixture, "secret", "Secret refunds").await;
    let outsider = member(fixture, &[]).await;
    for typed in ["secret", "refunds", "T-1", "refudns"] {
        assert!(
            found(fixture, &outsider, typed, None).await.is_empty(),
            "{typed}"
        );
    }
    assert_eq!(
        found(fixture, &outsider, "team", None).await,
        ["Space Team @team"]
    );
    for typed in [" ", "ref\0unds"] {
        let query = SearchQuery::builder().q(typed).build();
        let answer = search_records(&fixture.state, &outsider, &query).await;
        assert!(
            matches!(answer, Err(SearchError::InvalidQuery)),
            "{typed:?}"
        );
    }
    for space in ["secret", "te\0am"] {
        let query = SearchQuery::builder()
            .q("team")
            .space(Some(space.to_owned()))
            .build();
        let answer = search_records(&fixture.state, &outsider, &query).await;
        assert!(
            matches!(answer, Err(SearchError::Access(SpaceAccessError::NotFound))),
            "{space:?}"
        );
    }
}

async fn assert_removed_person(fixture: &Fixture) {
    fixture.space().await;
    fixture.task("Refunds").await;
    let removed = member(fixture, &[SPACE]).await;
    assert_eq!(
        found(fixture, &removed, "refunds", None).await,
        ["Task Refunds @team"]
    );
    remove_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        RemovalConfirmation::Confirmed,
    )
    .await
    .unwrap();
    for typed in ["refunds", "T-1", "team"] {
        assert!(
            found(fixture, &removed, typed, None).await.is_empty(),
            "{typed}"
        );
    }
}

async fn assert_deleted_space(fixture: &Fixture) {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    add_space(fixture, owner, "Ops", SpaceVisibility::Open).await;
    task_in(fixture, "ops", "Vendor refunds").await;
    archive_space(state, owner, "ops", true).await.unwrap();
    let archived = search(fixture, owner, "vendor", None).await;
    assert!(archived.groups[0].items[0].space_archived);
    delete_space(state, owner, "ops", true, Some("Ops"))
        .await
        .unwrap();
    for typed in ["vendor", "T-1", "ops", "vednor"] {
        assert!(
            found(fixture, owner, typed, None).await.is_empty(),
            "{typed}"
        );
    }
}

async fn assert_policy_refusal(fixture: &Fixture) {
    fixture.space().await;
    let ops = add_space(fixture, &fixture.person, "Ops", SpaceVisibility::Open).await;
    for _ in 0..5 {
        fixture.task("Refunds").await;
    }
    task_in(fixture, "ops", "Refunds refused").await;
    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_task",
            space_id: Some(ops),
        })),
        ..Gates::default()
    });
    let query = SearchQuery::builder().q("refunds").build();
    let results = search_records(&state, &fixture.person, &query)
        .await
        .unwrap();
    assert_eq!(results.groups[0].items.len(), 5);
    assert!(!results.groups[0].more);
}

async fn assert_agent_spaces(fixture: &Fixture) {
    fixture.space().await;
    add_space(fixture, &fixture.person, "Ops", SpaceVisibility::Open).await;
    fixture.task("Refunds").await;
    task_in(fixture, "ops", "Vendor refunds").await;
    assert_eq!(
        found(fixture, &fixture.agent, "refunds", None).await,
        ["Task Refunds @team"]
    );
    assert!(found(fixture, &fixture.agent, "ops", None).await.is_empty());
}

async fn add_space(
    fixture: &Fixture,
    owner: &Caller,
    name: &str,
    visibility: SpaceVisibility,
) -> String {
    let input = NewSpace::new(name.to_owned(), None)
        .unwrap()
        .with_visibility(visibility);
    fixture
        .state
        .run_write(async |write| create_space(write, owner, input).await)
        .await
        .unwrap()
        .0
        .id
}

// Only agents create tasks, and `fixture.agent` stays in `team` alone.
async fn task_in(fixture: &Fixture, space: &str, name: &str) {
    let writer = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: format!("{space}-writer"),
        }),
        ..fixture.agent.clone()
    };
    fixture.join_agent(&writer, space).await;
    new_task_in_space(&fixture.state, &writer, space, name).await;
}

async fn member(fixture: &Fixture, spaces: &[&str]) -> Caller {
    let resolver = TestCallerResolver::default();
    org_member(&fixture.state, &resolver, &fixture.person, "bob", spaces)
        .await
        .0
}

async fn search(fixture: &Fixture, caller: &Caller, q: &str, space: Option<&str>) -> SearchResults {
    let query = SearchQuery::builder()
        .q(q)
        .space(space.map(str::to_owned))
        .build();
    search_records(&fixture.state, caller, &query)
        .await
        .unwrap()
}

async fn found(fixture: &Fixture, caller: &Caller, q: &str, space: Option<&str>) -> Vec<String> {
    search(fixture, caller, q, space)
        .await
        .groups
        .into_iter()
        .flat_map(|group| group.items)
        .map(|hit| format!("{:?} {} @{}", hit.kind, hit.name, hit.space.slug))
        .collect()
}

async fn assert_task_followed(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Refunds").await;
    let changes = TaskChanges::builder()
        .title(Some(title("Vendor payouts")))
        .build();
    fixture
        .state
        .run_write(async |write| change_task(write, &fixture.agent, target(&task), changes).await)
        .await
        .unwrap();
    let names = stored_names(fixture, "task").await;
    assert_eq!(names, ["\nt 1\nvendor payouts\n"]);
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(&task)).await)
        .await
        .unwrap();
    assert!(stored_names(fixture, "task").await.is_empty());
}

async fn assert_knowledge_removed(fixture: &Fixture) {
    fixture.space().await;
    let entry = guide();
    fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &fixture.person, SPACE, entry).await)
        .await
        .unwrap();
    let names = stored_names(fixture, "knowledge").await;
    assert_eq!(names, ["\nk 1\nguide\nguide\n"]);
    let removed = KnowledgeTarget::from_reference("K-1".to_owned()).unwrap();
    let removed = VersionedKnowledgeTarget::new(removed, 1).unwrap();
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, removed).await
        })
        .await
        .unwrap();
    assert!(stored_names(fixture, "knowledge").await.is_empty());
}

async fn assert_proposal_declined(fixture: &Fixture) {
    fixture.space().await;
    let owner = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let content = PersonRequestContent::Create {
        entry: guide(),
        rationale: Some("Improve the guide".to_owned()),
    };
    let submitted = fixture
        .state
        .run_write(async |write| {
            let source = PersonRequestSource::Space(SPACE);
            submit_person_requests(write, &fixture.agent, source, vec![content]).await
        })
        .await
        .unwrap()
        .remove(0);
    let key = submitted.person_request.details.key.as_deref().unwrap();
    let request = read_person_request(&fixture.state, &owner, SPACE, key)
        .await
        .unwrap();
    let hash = request.details.proposals[0].hash.clone();
    let proposal = &submitted.proposal_ids[0];
    let rejection = PersonRequestRejection::new(hash, None, None, None).unwrap();
    fixture
        .state
        .run_write(async |write| {
            reject_person_request(write, &owner, SPACE, proposal, rejection).await
        })
        .await
        .unwrap();
    assert!(stored_names(fixture, "knowledge").await.is_empty());
}

fn guide() -> NewKnowledgeEntry {
    NewKnowledgeEntry::new(
        "Guide".to_owned(),
        None,
        "Summary".to_owned(),
        "Body".to_owned(),
    )
    .unwrap()
}

// No read returns a stored name, and only the table shows text a write left behind.
async fn stored_names(fixture: &Fixture, kind: &str) -> Vec<String> {
    let query = Query::select()
        .column(Alias::new("name"))
        .from(Alias::new("space_search_name"))
        .and_where(Expr::col(Alias::new("kind")).eq(kind))
        .to_owned();
    let rows = fixture.database.query_all(&query).await.unwrap();
    rows.iter()
        .map(|row| row.try_get("", "name").unwrap())
        .collect()
}
