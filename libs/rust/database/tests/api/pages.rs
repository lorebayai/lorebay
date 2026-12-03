use chrono::{DateTime, Utc};
use lorebay_database::{Database, Keyset, fetch_page};
use lorebay_types::{KeysetPosition, SortKey};
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder,
    QuerySelect, Schema,
};
use uuid::Uuid;

use crate::helpers::{TestDatabase, test_database};

const NOTE_KEYSET: Keyset<note::Entity> = Keyset {
    sort: note::Column::WrittenAt,
    id: note::Column::Id,
    position,
};

#[tokio::test]
async fn fetch_page_keeps_place_when_items_are_added_before_cursor() {
    let test = note_database().await;
    let notes = [1, 2, 3, 4, 5].map(note_at);
    let [first, second, third, fourth, fifth] = notes.clone();
    insert_notes(&test.database, notes.into_iter().rev()).await;

    let connection = test.database.connection();
    let query = note::Entity::find().order_by_desc(note::Column::WrittenAt);
    let keyset = NOTE_KEYSET;
    let page = fetch_page(connection, query.clone(), &keyset, None, 2)
        .await
        .expect("a caller can start at the beginning of the list");
    assert_eq!(
        page.items,
        [first, second.clone()],
        "the earliest notes come first"
    );
    assert_eq!(
        page.next,
        Some(position(&second)),
        "the first continuation is the last returned note's position"
    );

    insert_notes(&test.database, [note_at(0)]).await;
    let after = page.next.as_ref();
    let page = fetch_page(connection, query.clone(), &keyset, after, 2)
        .await
        .expect("a caller can continue after an insertion");
    assert_eq!(
        page.items,
        [third, fourth.clone()],
        "an earlier insert leaves the boundary fixed"
    );
    assert_eq!(
        page.next,
        Some(position(&fourth)),
        "the second continuation is the last returned note's position"
    );

    let page = fetch_page(connection, query, &keyset, page.next.as_ref(), 2)
        .await
        .expect("a caller can read the remaining notes");
    assert_eq!(
        page.items,
        [fifth],
        "a final page may be shorter than the requested limit"
    );
    assert_eq!(page.next, None, "the final page has no continuation");
}

#[tokio::test]
async fn fetch_page_applies_offset_only_to_first_page() {
    let test = note_database().await;
    let mut notes = [0, 1, 2, 3, 3, 5, 6].map(note_at);
    notes[3..5].sort_unstable_by_key(|note| note.id);
    let [excluded, _, second, third, fourth, fifth, sixth] = notes.clone();
    insert_notes(&test.database, notes.into_iter().rev()).await;

    let connection = test.database.connection();
    let query = note::Entity::find()
        .filter(note::Column::WrittenAt.gt(excluded.written_at))
        .offset(1);
    let keyset = NOTE_KEYSET;
    let page = fetch_page(connection, query.clone(), &keyset, None, 2)
        .await
        .expect("a caller can start with an offset from the filtered list");
    assert_eq!(
        page.items,
        [second, third.clone()],
        "the first page starts after the filtered list's offset"
    );
    assert_eq!(
        page.next,
        Some(position(&third)),
        "the cursor follows the last returned note"
    );

    let after = page.next.as_ref();
    let page = fetch_page(connection, query.clone(), &keyset, after, 2)
        .await
        .expect("a caller can continue through the same query");
    assert_eq!(
        page.items,
        [fourth, fifth.clone()],
        "the cursor resumes inside a group sharing one timestamp"
    );
    assert_eq!(
        page.next,
        Some(position(&fifth)),
        "a remaining row keeps the cursor available"
    );

    let page = fetch_page(connection, query, &keyset, page.next.as_ref(), 2)
        .await
        .expect("a caller can reach the end through the same query");
    assert_eq!(page.items, [sixth], "every remaining note is reachable");
    assert_eq!(page.next, None, "the final page has no continuation");
}

#[expect(
    clippy::expect_used,
    reason = "pagination scenarios require a fixture table"
)]
async fn note_database() -> TestDatabase {
    let test = test_database().await;
    let schema = Schema::new(test.admin.get_database_backend());
    test.admin
        .execute(&schema.create_table_from_entity(note::Entity))
        .await
        .expect("pagination needs a table ordered by time and ID");
    test
}

#[expect(
    clippy::expect_used,
    reason = "pagination scenarios require committed fixture rows"
)]
async fn insert_notes(database: &Database, notes: impl IntoIterator<Item = note::Model>) {
    let notes = notes
        .into_iter()
        .map(IntoActiveModel::into_active_model)
        .collect::<Vec<_>>();
    database
        .write(async |transaction| note::Entity::insert_many(notes).exec(transaction).await)
        .await
        .expect("committed notes are visible to the reader");
}

#[expect(
    clippy::expect_used,
    reason = "fixture times are within the supported timestamp range"
)]
fn note_at(seconds: i64) -> note::Model {
    note::Model {
        id: Uuid::now_v7(),
        written_at: DateTime::<Utc>::from_timestamp_secs(seconds)
            .expect("fixture timestamps fit in the database's time range")
            .fixed_offset(),
    }
}

fn position(note: &note::Model) -> KeysetPosition {
    KeysetPosition {
        sort_key: SortKey::Time(note.written_at.into()),
        id: note.id,
    }
}

mod note {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "note")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub written_at: DateTimeWithTimeZone,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
