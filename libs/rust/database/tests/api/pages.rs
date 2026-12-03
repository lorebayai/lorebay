use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use lorebay_database::{Database, Keyset, fetch_page};
use lorebay_types::{
    CursorBinding, KeysetPosition, SortKey, decode_keyset_cursor, encode_keyset_cursor,
};
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder,
    QuerySelect, Schema, Set,
};
use uuid::{Builder, Uuid};

use crate::helpers::{Backend, TestDatabase, backend, test_database};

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

#[tokio::test]
async fn fetch_page_with_limit_one_walks_rows_with_nanosecond_times() {
    let test = note_database().await;
    let mut notes = [note_at(1), note_at(1)];
    // Postgres truncates both timestamps to the same microsecond.
    notes.sort_unstable_by_key(|note| note.id);
    let [mut first, mut second] = notes;
    first.written_at += TimeDelta::nanoseconds(123);
    second.written_at += TimeDelta::nanoseconds(124);
    let (first_id, second_id) = (first.id, second.id);
    insert_notes(&test.database, [second, first]).await;

    let binding = CursorBinding::builder()
        .list("notes")
        .caller("account:1")
        .version(1_u16)
        .build();
    let connection = test.database.connection();
    let query = note::Entity::find();
    let page = fetch_page(connection, query.clone(), &NOTE_KEYSET, None, 1)
        .await
        .expect("a caller can start at the beginning of the list");
    assert_eq!(
        page.items.iter().map(|note| note.id).collect::<Vec<_>>(),
        [first_id],
        "the first note leads in timestamp and ID order"
    );

    let next = page.next.expect("another note remains");
    let cursor = encode_keyset_cursor(&binding, &next);
    let after =
        decode_keyset_cursor(&binding, &cursor).expect("a caller can reuse its continuation");
    let page = fetch_page(connection, query, &NOTE_KEYSET, Some(&after), 1)
        .await
        .expect("a caller can continue after the first note");
    assert_eq!(
        page.items.iter().map(|note| note.id).collect::<Vec<_>>(),
        [second_id],
        "the continuation excludes the first note"
    );
    assert_eq!(page.next, None, "both notes have been returned");
}

#[tokio::test]
async fn fetch_page_orders_every_fraction_width_on_sqlite() {
    let test = note_database().await;
    let t =
        DateTime::from_timestamp_secs(1_764_000_000).expect("the fixture time is representable");
    let notes = [
        (4, t),
        (2, t + TimeDelta::nanoseconds(500_000_000)),
        (3, t + TimeDelta::nanoseconds(500_000_001)),
        (1, t + TimeDelta::nanoseconds(500_001_000)),
        (0, t + TimeDelta::seconds(1)),
    ]
    .map(|(id, time)| {
        (
            Builder::from_unix_timestamp_millis(id, &[0; 10]).into_uuid(),
            time,
        )
    });
    insert_fraction_width_notes(&test.database, notes).await;

    let mut expected = notes;
    // Postgres truncates the third instant to the second, so their IDs break the tie.
    if backend() == Backend::Postgres {
        expected[2].1 = expected[1].1;
    }

    let binding = CursorBinding::builder()
        .list("notes")
        .caller("account:1")
        .version(1_u16)
        .build();
    let connection = test.database.connection();
    let mut after = None;
    let mut expected = expected.into_iter().peekable();
    while let Some((id, written_at)) = expected.next() {
        let page = fetch_page(
            connection,
            note::Entity::find(),
            &NOTE_KEYSET,
            after.as_ref(),
            1,
        )
        .await
        .expect("a caller can page over UTC notes");
        assert_eq!(
            page.items,
            [note::Model {
                id,
                written_at: written_at.fixed_offset(),
            }],
            "each page contains the next note in stored timestamp and ID order"
        );
        after = page.next.map(|next| {
            let cursor = encode_keyset_cursor(&binding, &next);
            decode_keyset_cursor(&binding, &cursor).expect("a caller can reuse each continuation")
        });
        assert_eq!(
            after,
            expected.peek().map(|_| KeysetPosition {
                id,
                sort_key: SortKey::Time(written_at.into()),
            }),
            "a continuation points to the returned note while another remains"
        );
    }
}

#[expect(
    clippy::expect_used,
    reason = "the scenario needs committed rows through both timestamp bindings"
)]
async fn insert_fraction_width_notes(database: &Database, notes: [(Uuid, DateTime<Utc>); 5]) {
    let [first, millis, (id, nanos), micros, last] = notes;
    let utc_offset = FixedOffset::east_opt(0).expect("zero is a valid UTC offset");
    let fixed_note = note::ActiveModel {
        id: Set(id),
        written_at: Set(nanos.with_timezone(&utc_offset)),
    };
    let utc_notes = [last, micros, millis, first].map(|(id, written_at)| utc_note::ActiveModel {
        id: Set(id),
        written_at: Set(written_at),
    });

    database
        .write(async |transaction| {
            note::Entity::insert(fixed_note).exec(transaction).await?;
            utc_note::Entity::insert_many(utc_notes)
                .exec(transaction)
                .await
        })
        .await
        .expect("both timestamp bindings produce visible notes");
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

mod utc_note {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "note")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub written_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
