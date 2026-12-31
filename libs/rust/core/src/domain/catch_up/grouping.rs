use std::collections::BTreeSet;
use std::time::Duration;

use lorebay_types::sha256_hex;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbBackend,
    DbErr, EntityTrait, QueryFilter,
};
use uuid::Uuid;

use crate::entity::{change_card as card, indexed_change};

pub(in crate::domain) const LIVE_INSTANCE: i64 = 1;
const CARD_LOCK_CLASS: i32 = 0x6375_6364;

pub(super) type Anchor = (&'static str, Uuid);

pub(super) async fn lock_anchors(
    tx: &DatabaseTransaction,
    anchors: impl IntoIterator<Item = Anchor>,
) -> Result<(), DbErr> {
    if tx.get_database_backend() == DbBackend::Postgres {
        let mut keys: Vec<_> = anchors
            .into_iter()
            .map(|(kind, id)| {
                let hash = sha256_hex(&format!("{kind}/{id}"));
                u32::from_str_radix(&hash[..8], 16).map(|key| i32::from_be_bytes(key.to_be_bytes()))
            })
            .collect::<Result<_, _>>()
            .map_err(|error| DbErr::Custom(error.to_string()))?;
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            tx.execute(
                Query::select().expr(
                    Func::cust(Alias::new("pg_advisory_xact_lock"))
                        .arg(CARD_LOCK_CLASS)
                        .arg(key),
                ),
            )
            .await?;
        }
    }
    Ok(())
}

pub(super) async fn assign(
    tx: &DatabaseTransaction,
    change: &indexed_change::Model,
    ((kind, anchor), grouped_within): (Anchor, Duration),
    aliases: &mut BTreeSet<CardKey>,
) -> Result<Uuid, DbErr> {
    use card::Column as C;
    let at = change.event_time;
    let instance = change.instance_number;
    let key = (at, change.change_id);
    let matches = card::Entity::find()
        .filter(C::InstanceNumber.eq(instance))
        .filter(C::TenantId.eq(change.tenant_id))
        .filter(C::AnchorKind.eq(kind))
        .filter(C::AnchorId.eq(anchor))
        .filter(C::MergedInto.is_null())
        .filter(C::FirstAt.lte(at + grouped_within))
        .filter(C::LastAt.gte(at - grouped_within))
        .all(tx)
        .await?;
    let earliest = matches.iter().map(|card| (card.first_at, card.id)).min();
    let (first_at, survivor) = earliest.map_or(key, |existing| key.min(existing));
    let last_at = matches.iter().map(|card| card.last_at).fold(at, Ord::max);
    if survivor == change.change_id {
        card::Entity::insert(card::ActiveModel {
            instance_number: Set(instance),
            id: Set(survivor),
            tenant_id: Set(change.tenant_id),
            space_id: Set(change.space_id),
            anchor_kind: Set(kind.into()),
            anchor_id: Set(anchor),
            first_at: Set(first_at),
            last_at: Set(last_at),
            merged_into: Set(None),
        })
        .exec(tx)
        .await?;
    } else {
        card::Entity::update_many()
            .filter(C::InstanceNumber.eq(instance))
            .filter(C::Id.eq(survivor))
            .col_expr(C::LastAt, Expr::val(last_at))
            .exec(tx)
            .await?;
    }
    let absorbed: BTreeSet<_> = matches
        .into_iter()
        .map(|card| card.id)
        .filter(|id| *id != survivor)
        .collect();
    if !absorbed.is_empty() {
        aliases.extend(absorbed.iter().map(|&id| (instance, id)));
        card::Entity::update_many()
            .filter(C::InstanceNumber.eq(instance))
            .filter(
                Condition::any()
                    .add(C::Id.is_in(absorbed.clone()))
                    .add(C::MergedInto.is_in(absorbed)),
            )
            .col_expr(C::MergedInto, Expr::val(survivor))
            .exec(tx)
            .await?;
    }
    Ok(survivor)
}

pub(super) type CardKey = (i64, Uuid);

pub(super) fn pair((instance, id): CardKey) -> Expr {
    Expr::tuple([Expr::val(instance), Expr::val(id)])
}

pub(super) fn card_key() -> Expr {
    Expr::tuple([card::Column::InstanceNumber, card::Column::Id].map(Expr::col))
}

pub(super) async fn remove_empty_cards(
    tx: &DatabaseTransaction,
    cards: BTreeSet<CardKey>,
) -> Result<(), DbErr> {
    use card::Column as C;
    use indexed_change::Column as I;
    let owned = Query::select()
        .expr(Expr::val(1))
        .from(indexed_change::Entity)
        .and_where(Expr::col(I::CardId).eq(Expr::col((card::Entity, C::Id))))
        .and_where(
            Expr::col((indexed_change::Entity, I::InstanceNumber))
                .eq(Expr::col((card::Entity, C::InstanceNumber))),
        )
        .to_owned();
    let cards: Vec<_> = cards.into_iter().collect();
    for batch in cards.chunks(250) {
        card::Entity::delete_many()
            .filter(card_key().is_in(batch.iter().copied().map(pair)))
            .filter(Expr::exists(owned.clone()).not())
            .exec(tx)
            .await?;
    }
    Ok(())
}
