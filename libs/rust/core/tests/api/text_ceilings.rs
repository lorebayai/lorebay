use lorebay_core::{LinkAddress, NewAgentFileLink, link_agent_file};
use sea_orm::sea_query::{Alias, Query};
use sea_orm::{ConnectionTrait, DbErr};

use super::helpers::{Fixture, new_task, target, with_postgres, with_sqlite};
use super::knowledge::create;

#[tokio::test]
async fn write_saves_knowledge_content_at_text_ceiling() {
    databases(async |fixture| {
        create_entry(fixture).await;
        let content = "\u{1F600}".repeat(500_000);

        let saved = update(fixture, "space_knowledge_version", [("content", content)]).await;

        assert_eq!(saved.unwrap(), 1);
    })
    .await;
}

#[tokio::test]
async fn write_saves_knowledge_path_at_indexed_line_ceiling() {
    databases(async |fixture| {
        create_entry(fixture).await;
        let path = random_four_byte_text(500);
        let key = path.to_lowercase();

        let values = [("path", path), ("path_key", key)];
        let saved = update(fixture, "space_knowledge", values).await;

        assert_eq!(saved.unwrap(), 1);
    })
    .await;
}

#[tokio::test]
async fn write_saves_link_address_at_link_ceiling() {
    databases(async |fixture| {
        link_file(fixture).await;
        let mut bytes = vec![0; 2_500];
        getrandom::fill(&mut bytes).unwrap();
        // Random, so that Postgres can't compress the index entry.
        let address: String = bytes
            .into_iter()
            .map(|byte| char::from(b'!' + byte % 94))
            .collect();

        for address in [address, random_four_byte_text(625)] {
            let values = [("link_address", address)];
            let saved = update(fixture, "space_agent_file", values).await;

            assert_eq!(saved.unwrap(), 1);
        }
    })
    .await;
}

#[tokio::test]
async fn write_refuses_link_address_over_link_ceiling_in_bytes() {
    databases(async |fixture| {
        link_file(fixture).await;
        let address = random_four_byte_text(626);

        let values = [("link_address", address)];
        let error = update(fixture, "space_agent_file", values)
            .await
            .unwrap_err();

        assert!(
            format!("{error}").contains("space_agent_file_link_address_check"),
            "{error}"
        );
    })
    .await;
}

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_sqlite(async |fixture, _| run(fixture).await).await;
    with_postgres(async |fixture| run(fixture).await).await;
}

async fn create_entry(fixture: &Fixture) {
    fixture.space().await;
    create(&fixture.state, &fixture.person, "Guide", "Summary", "Body")
        .await
        .unwrap();
}

async fn link_file(fixture: &Fixture) {
    fixture.space().await;
    let task = new_task(&fixture.state, &fixture.agent, "Link").await;
    let address = LinkAddress::try_from("https://example.com/ref".to_owned()).unwrap();
    let link = NewAgentFileLink::builder().address(address).build();
    fixture
        .state
        .run_write(async |write| link_agent_file(write, &fixture.agent, target(&task), link).await)
        .await
        .unwrap();
}

async fn update<const N: usize>(
    fixture: &Fixture,
    table: &str,
    values: [(&str, String); N],
) -> Result<u64, String> {
    let mut statement = Query::update();
    statement.table(Alias::new(table));
    for (column, value) in values {
        statement.value(Alias::new(column), value);
    }
    fixture
        .runtime
        .write(async |transaction| {
            Ok::<_, DbErr>(transaction.execute(&statement).await?.rows_affected())
        })
        .await
        .map_err(|error| format!("{error:?}"))
}

fn random_four_byte_text(length: usize) -> String {
    let mut bytes = vec![0; length * 2];
    getrandom::fill(&mut bytes).unwrap();
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| 0x1_0000 + u32::from(u16::from_le_bytes(pair)))
        .map(|code| char::from_u32(code).unwrap())
        .collect()
}
