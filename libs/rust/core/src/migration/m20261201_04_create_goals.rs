use lorebay_types::{LINE_CEILING, LINK_CEILING, TEXT_CEILING};
use sea_orm_migration::prelude::Table as TableBuilder;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::*;

use super::identifiers::*;
use super::{byte_length, composite_fk, index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(goal()).await?;
        manager.create_table(terms()).await?;
        manager.create_table(check()).await?;
        manager.create_table(term_check()).await?;
        manager.create_table(pursuit()).await?;
        create_pursuit_indexes(manager).await?;
        manager
            .create_index(index(
                "space_goal_pursuit_tenant_id_agent_id_sponsor_person_id_idx",
                SpaceGoalPursuit::Table,
                [
                    SpaceGoalPursuit::TenantId,
                    SpaceGoalPursuit::AgentId,
                    SpaceGoalPursuit::SponsorPersonId,
                ],
            ))
            .await?;
        manager.create_table(round()).await?;
        manager.create_table(round_decision()).await?;
        manager.create_table(round_found()).await?;
        manager.create_table(verifier()).await?;
        create_spend_reports(manager).await?;
        manager.create_table(period()).await?;
        manager.create_table(goal_update()).await?;
        manager.create_table(update_result()).await?;
        create_goal_indexes(manager).await?;
        Ok(())
    }
}

fn goal() -> TableCreateStatement {
    use SpaceGoal::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(big_integer(Number))
        .col(text_uniq(LinkToken))
        .col(text(Title))
        .col(text(State))
        .col(text(Kind))
        .col(uuid(OwnerPersonId))
        .col(big_integer(TermsVersion))
        .col(big_integer(Revision))
        .col(big_integer(NextCheckNumber).default(1))
        .col(text_null(ConfirmationState))
        .col(text_null(ConfirmationHead))
        .col(integer_null(ConfirmationClaimed))
        .col(json_binary_null(ConfirmationChecks))
        .col(big_integer_null(ConfirmationVersion))
        .col(boolean(ConfirmationIndependent).default(false))
        .col(uuid_null(ConfirmationSupersededRequestId))
        .col(text_null(NotYetReason))
        .col(timestamp_with_time_zone_null(NotYetAt))
        .col(uuid_null(NotYetBy))
        .col(uuid_null(NotYetCheckId))
        .col(text_null(Health))
        .col(json_binary_null(HealthRules))
        .col(timestamp_with_time_zone_null(HealthDueAt))
        .col(timestamp_with_time_zone_null(FinishedAt))
        .col(uuid_null(FinishedByPersonId))
        .col(text_null(DropReason))
        .col(timestamp_with_time_zone(ActiveSince))
        .col(uuid_null(PassedFromPersonId))
        .col(text_null(PassedCause))
        .col(timestamp_with_time_zone_null(PassedAt))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(timestamp_with_time_zone(UpdatedAt))
        .to_owned();
    goal_constraints(&mut table);
    table
}

fn goal_constraints(table: &mut TableCreateStatement) {
    use SpaceGoal::*;
    table
        .index(
            Index::create()
                .name("space_goal_tenant_id_id_key")
                .unique()
                .col(TenantId)
                .col(Id),
        )
        .index(
            Index::create()
                .name("space_goal_tenant_id_space_id_id_key")
                .unique()
                .col(TenantId)
                .col(SpaceId)
                .col(Id),
        )
        .index(
            Index::create()
                .name("space_goal_space_id_number_key")
                .unique()
                .col(SpaceId)
                .col(Number),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_tenant_id_space_id_fkey",
            SpaceGoal::Table,
            (TenantId, SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_tenant_id_owner_person_id_fkey",
            SpaceGoal::Table,
            (TenantId, OwnerPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_tenant_id_passed_from_person_id_fkey",
            SpaceGoal::Table,
            (TenantId, PassedFromPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
    table.foreign_key(&mut composite_fk(
        "space_goal_tenant_id_finished_by_person_id_fkey",
        SpaceGoal::Table,
        (TenantId, FinishedByPersonId),
        SpacePerson::Table,
        (SpacePerson::TenantId, SpacePerson::Id),
    ));
    confirmation_constraints(table);
    goal_checks(table);
}

fn confirmation_constraints(table: &mut TableCreateStatement) {
    use SpaceGoal::*;
    table.foreign_key(&mut composite_fk(
        "space_goal_tenant_id_not_yet_by_fkey",
        SpaceGoal::Table,
        (TenantId, NotYetBy),
        SpacePerson::Table,
        (SpacePerson::TenantId, SpacePerson::Id),
    ));
    table.check((
        "space_goal_confirmation_state_check",
        Expr::col(ConfirmationState).is_in(["waiting", "not_yet"]),
    ));
    table.check((
        "space_goal_not_yet_reason_check",
        length(NotYetReason).between(1, TEXT_CEILING),
    ));
}

fn terms() -> TableCreateStatement {
    use SpaceGoalTerms::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(GoalId))
        .col(big_integer(Version))
        .col(text(Title))
        .col(json_binary(Outcome))
        .col(json_binary_null(Constraints))
        .col(text_null(Deadline))
        .col(text_null(Period))
        .col(text(Cadence))
        .col(double_null(BudgetAmount))
        .col(text_null(BudgetUnit))
        .col(json_binary_null(BudgetWords))
        .col(json_binary(Gates))
        .col(boolean(ReopenedFromAchieved).default(false))
        .col(uuid(MadeByPersonId))
        .col(uuid_null(DecisionId))
        .col(boolean(Edited).default(false))
        .col(uuid_null(TakesBackDecisionId))
        .col(text(MadeChannel))
        .col(timestamp_with_time_zone(MadeAt))
        .col(timestamp_with_time_zone(CreatedAt))
        .to_owned();
    terms_constraints(&mut table);
    table
}

fn terms_constraints(table: &mut TableCreateStatement) {
    use SpaceGoalTerms::*;
    table
        .index(
            Index::create()
                .name("space_goal_terms_tenant_id_id_key")
                .unique()
                .col(TenantId)
                .col(Id),
        )
        .index(
            Index::create()
                .name("space_goal_terms_goal_id_version_key")
                .unique()
                .col(GoalId)
                .col(Version),
        )
        .index(
            Index::create()
                .name("space_goal_terms_tenant_id_goal_id_version_key")
                .unique()
                .col(TenantId)
                .col(GoalId)
                .col(Version),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_terms_tenant_id_goal_id_fkey",
            SpaceGoalTerms::Table,
            (TenantId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_terms_tenant_id_made_by_person_id_fkey",
            SpaceGoalTerms::Table,
            (TenantId, MadeByPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
    terms_checks(table);
}

fn check() -> TableCreateStatement {
    use SpaceGoalCheck::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(GoalId))
        .col(big_integer(Number))
        .col(timestamp_with_time_zone(CreatedAt))
        .to_owned();
    check_constraints(&mut table);
    table
}

fn check_constraints(table: &mut TableCreateStatement) {
    use SpaceGoalCheck::*;
    table
        .index(
            Index::create()
                .name("space_goal_check_tenant_id_id_key")
                .unique()
                .col(TenantId)
                .col(Id),
        )
        .index(
            Index::create()
                .name("space_goal_check_tenant_id_goal_id_id_key")
                .unique()
                .col(TenantId)
                .col(GoalId)
                .col(Id),
        )
        .index(
            Index::create()
                .name("space_goal_check_goal_id_number_key")
                .unique()
                .col(GoalId)
                .col(Number),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_check_tenant_id_goal_id_fkey",
            SpaceGoalCheck::Table,
            (TenantId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::Id),
        ));
}

fn term_check() -> TableCreateStatement {
    use SpaceGoalTermCheck::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(GoalId))
        .col(big_integer(Version))
        .col(uuid(CheckId))
        .col(uuid(TenantId))
        .col(integer(Position))
        .col(json_binary(Wording))
        .col(big_integer(WordingVersion))
        .col(json_binary_null(EvidenceNeeded))
        .col(text(Kind))
        .col(text_null(TargetName))
        .col(text_null(TargetUnit))
        .col(text_null(TargetDirection))
        .col(double_null(TargetBaseline))
        .col(double_null(TargetValue))
        .col(uuid_null(DeciderPersonId))
        .primary_key(
            Index::create()
                .name("space_goal_term_check_pkey")
                .col(GoalId)
                .col(Version)
                .col(CheckId),
        )
        .to_owned();
    term_check_constraints(&mut table);
    table
}

fn term_check_constraints(table: &mut TableCreateStatement) {
    use SpaceGoalTermCheck::*;
    table
        .foreign_key(&mut composite_fk(
            "space_goal_term_check_tenant_id_goal_id_fkey",
            SpaceGoalTermCheck::Table,
            (TenantId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_term_check_tenant_id_decider_person_id_fkey",
            SpaceGoalTermCheck::Table,
            (TenantId, DeciderPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_term_check_tenant_id_goal_id_version_fkey",
            SpaceGoalTermCheck::Table,
            (TenantId, GoalId, Version),
            SpaceGoalTerms::Table,
            (
                SpaceGoalTerms::TenantId,
                SpaceGoalTerms::GoalId,
                SpaceGoalTerms::Version,
            ),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_term_check_tenant_id_check_id_fkey",
            SpaceGoalTermCheck::Table,
            (TenantId, CheckId),
            SpaceGoalCheck::Table,
            (SpaceGoalCheck::TenantId, SpaceGoalCheck::Id),
        ));
    term_check_checks(table);
}

fn pursuit() -> TableCreateStatement {
    use SpaceGoalPursuit::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(GoalId))
        .col(uuid(AgentId))
        .col(uuid(SponsorPersonId))
        .col(timestamp_with_time_zone(StartedAt))
        .col(timestamp_with_time_zone_null(EndedAt))
        .col(text_null(EndReason))
        .col(text_null(EndReasonCode))
        .col(json_binary_null(EndReasonValues))
        .col(text_null(GoalMode))
        .col(timestamp_with_time_zone_null(GoalModeBoundAt))
        .check((
            "space_goal_pursuit_end_reason_code_values_check",
            Expr::col(EndReasonCode)
                .is_null()
                .eq(Expr::col(EndReasonValues).is_null()),
        ))
        .check((
            "space_goal_pursuit_end_reason_code_check",
            length(EndReasonCode).between(1, 100),
        ))
        .check((
            "space_goal_pursuit_end_reason_words_code_check",
            Expr::col(EndReason)
                .is_null()
                .or(Expr::col(EndReasonCode).is_null()),
        ))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(timestamp_with_time_zone(UpdatedAt))
        .to_owned();
    pursuit_constraints(&mut table);
    table
}

fn pursuit_constraints(table: &mut TableCreateStatement) {
    use SpaceGoalPursuit::*;
    table
        .check((
            "space_goal_pursuit_goal_mode_bound_at_check",
            Expr::col(GoalMode)
                .is_null()
                .eq(Expr::col(GoalModeBoundAt).is_null()),
        ))
        .check((
            "space_goal_pursuit_goal_mode_check",
            length(GoalMode).between(1, TEXT_CEILING),
        ))
        .index(
            Index::create()
                .name("space_goal_pursuit_tenant_id_id_key")
                .unique()
                .col(TenantId)
                .col(Id),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_pursuit_tenant_id_space_id_goal_id_fkey",
            SpaceGoalPursuit::Table,
            (TenantId, SpaceId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_pursuit_tenant_id_sponsor_person_id_fkey",
            SpaceGoalPursuit::Table,
            (TenantId, SponsorPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .check((
            "space_goal_pursuit_ended_at_end_reason_check",
            Expr::col(EndedAt).is_null().eq(Expr::col(EndReason)
                .is_null()
                .and(Expr::col(EndReasonCode).is_null())),
        ))
        .check((
            "space_goal_pursuit_end_reason_check",
            length(EndReason).between(1, TEXT_CEILING),
        ));
}

fn verifier() -> TableCreateStatement {
    use SpaceGoalVerifier::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(GoalId))
        .col(uuid(AgentId))
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(SponsorPersonId))
        .col(timestamp_with_time_zone(CreatedAt))
        .primary_key(
            Index::create()
                .name("space_goal_verifier_pkey")
                .col(GoalId)
                .col(AgentId),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_verifier_tenant_id_space_id_goal_id_fkey",
            SpaceGoalVerifier::Table,
            (TenantId, SpaceId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_verifier_tenant_id_sponsor_person_id_fkey",
            SpaceGoalVerifier::Table,
            (TenantId, SponsorPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}

async fn create_pursuit_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceGoalPursuit::*;
    let mut current = index("space_goal_pursuit_goal_id_key", Table, [GoalId]);
    current.unique().cond_where(Expr::col(EndedAt).is_null());
    manager.create_index(current).await?;
    manager
        .create_index(index(
            "space_goal_pursuit_goal_id_started_at_idx",
            Table,
            [GoalId, StartedAt],
        ))
        .await?;
    manager
        .create_index(index(
            "space_goal_pursuit_space_id_agent_id_idx",
            Table,
            [SpaceId, AgentId],
        ))
        .await
}

fn round() -> TableCreateStatement {
    use SpaceGoalRound::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(GoalId))
        .col(big_integer(Number))
        .col(uuid(PursuitId))
        .col(uuid(AgentId))
        .col(uuid(PersonId))
        .col(text(Headline))
        .col(text_null(PlanReadBack))
        .col(timestamp_with_time_zone(CreatedAt))
        .index(
            Index::create()
                .name("space_goal_round_goal_id_number_key")
                .unique()
                .col(GoalId)
                .col(Number),
        )
        .index(
            Index::create()
                .name("space_goal_round_tenant_id_id_key")
                .unique()
                .col(TenantId)
                .col(Id),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_round_tenant_id_goal_id_fkey",
            SpaceGoalRound::Table,
            (TenantId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_round_tenant_id_pursuit_id_fkey",
            SpaceGoalRound::Table,
            (TenantId, PursuitId),
            SpaceGoalPursuit::Table,
            (SpaceGoalPursuit::TenantId, SpaceGoalPursuit::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_round_tenant_id_person_id_fkey",
            SpaceGoalRound::Table,
            (TenantId, PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .check(("space_goal_round_number_check", Expr::col(Number).gte(1)))
        .check((
            "space_goal_round_headline_check",
            length(Headline).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_round_plan_read_back_check",
            Expr::col(PlanReadBack)
                .is_null()
                .or(length(PlanReadBack).between(1, TEXT_CEILING)),
        ))
        .to_owned()
}

fn round_decision() -> TableCreateStatement {
    use SpaceGoalRoundDecision::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(RoundId))
        .col(integer(Position))
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(big_integer(Number))
        .col(text(Choice))
        .col(text_null(Reason))
        .col(text_null(AlternativesRuledOut))
        .col(text_null(DeadEnds))
        .index(
            Index::create()
                .name("space_goal_round_decision_space_id_number_key")
                .unique()
                .col(SpaceId)
                .col(Number),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_round_decision_tenant_id_space_id_fkey",
            SpaceGoalRoundDecision::Table,
            (TenantId, SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .check((
            "space_goal_round_decision_number_check",
            Expr::col(Number).gte(1),
        ))
        .primary_key(
            Index::create()
                .name("space_goal_round_decision_pkey")
                .col(RoundId)
                .col(Position),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_round_decision_tenant_id_round_id_fkey",
            SpaceGoalRoundDecision::Table,
            (TenantId, RoundId),
            SpaceGoalRound::Table,
            (SpaceGoalRound::TenantId, SpaceGoalRound::Id),
        ))
        .check((
            "space_goal_round_decision_position_check",
            Expr::col(Position).gte(0),
        ))
        .to_owned();
    round_decision_checks(&mut table);
    table
}

fn round_decision_checks(table: &mut TableCreateStatement) {
    use SpaceGoalRoundDecision::*;
    table
        .check((
            "space_goal_round_decision_choice_check",
            length(Choice).between(1, TEXT_CEILING),
        ))
        .check((
            "space_goal_round_decision_reason_check",
            length(Reason).between(1, TEXT_CEILING),
        ))
        .check((
            "space_goal_round_decision_alternatives_ruled_out_check",
            length(AlternativesRuledOut).between(1, TEXT_CEILING),
        ))
        .check((
            "space_goal_round_decision_dead_ends_check",
            length(DeadEnds).between(1, TEXT_CEILING),
        ));
}

fn round_found() -> TableCreateStatement {
    use SpaceGoalRoundFound::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(RoundId))
        .col(integer(Position))
        .col(uuid(TenantId))
        .col(text(Words))
        .col(text_null(EvidenceLink))
        .primary_key(
            Index::create()
                .name("space_goal_round_found_pkey")
                .col(RoundId)
                .col(Position),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_round_found_tenant_id_round_id_fkey",
            SpaceGoalRoundFound::Table,
            (TenantId, RoundId),
            SpaceGoalRound::Table,
            (SpaceGoalRound::TenantId, SpaceGoalRound::Id),
        ))
        .check((
            "space_goal_round_found_position_check",
            Expr::col(Position).gte(0),
        ))
        .check((
            "space_goal_round_found_words_check",
            length(Words).between(1, TEXT_CEILING),
        ))
        .check((
            "space_goal_round_found_evidence_link_check",
            byte_length(EvidenceLink).between(1, LINK_CEILING),
        ))
        .to_owned()
}

fn goal_checks(table: &mut TableCreateStatement) {
    use SpaceGoal::*;
    table
        .check((
            "space_goal_state_check",
            Expr::col(State).is_in(["proposed", "active", "achieved", "dropped", "declined"]),
        ))
        .check((
            "space_goal_kind_check",
            Expr::col(Kind).is_in(["finite", "standing"]),
        ))
        .check((
            "space_goal_health_check",
            Expr::col(Health).is_in([
                "off_track",
                "blocked_goal",
                "at_risk",
                "update_missing",
                "on_track",
                "proposed",
            ]),
        ))
        .check((
            "space_goal_finished_check",
            Expr::col(State)
                .is_in(["achieved", "dropped"])
                .eq(Expr::col(FinishedAt).is_not_null())
                .and(
                    Expr::col(FinishedByPersonId)
                        .is_null()
                        .eq(Expr::col(FinishedAt).is_null()),
                ),
        ))
        .check((
            "space_goal_drop_reason_check",
            length(DropReason).between(1, TEXT_CEILING),
        ))
        .check(("space_goal_link_token_check", length(LinkToken).eq(8)))
        .check((
            "space_goal_title_check",
            length(Title).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_passed_cause_check",
            length(PassedCause).between(1, 32),
        ));
}

fn terms_checks(table: &mut TableCreateStatement) {
    use SpaceGoalTerms::*;
    table
        .check((
            "space_goal_terms_title_check",
            length(Title).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_terms_period_check",
            Expr::col(Period).is_in(["day", "week", "two_weeks", "month"]),
        ))
        .check((
            "space_goal_terms_cadence_check",
            Expr::col(Cadence).is_in(["daily", "weekly", "two_weeks", "monthly"]),
        ))
        .check((
            "space_goal_terms_made_channel_check",
            Expr::col(MadeChannel).is_in(["web", "cli", "chat", "step_up"]),
        ))
        .check(("space_goal_terms_deadline_check", length(Deadline).eq(10)))
        .check((
            "space_goal_terms_budget_unit_check",
            length(BudgetUnit).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_terms_budget_amount_check",
            Expr::col(BudgetAmount).gte(0),
        ))
        .check((
            "space_goal_terms_budget_check",
            Expr::col(BudgetAmount)
                .is_null()
                .eq(Expr::col(BudgetUnit).is_null())
                .and(
                    Expr::col(BudgetAmount)
                        .is_null()
                        .eq(Expr::col(BudgetWords).is_null()),
                ),
        ));
}

fn term_check_checks(table: &mut TableCreateStatement) {
    use SpaceGoalTermCheck::*;
    table
        .check((
            "space_goal_term_check_kind_check",
            Expr::col(Kind).is_in(["pass_fail", "target", "judgment"]),
        ))
        .check((
            "space_goal_term_check_target_direction_check",
            Expr::col(TargetDirection).is_in(["at_most", "at_least"]),
        ))
        .check((
            "space_goal_term_check_target_name_check",
            length(TargetName).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_term_check_target_unit_check",
            length(TargetUnit).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_term_check_kind_fields_check",
            Expr::col(Kind)
                .eq("target")
                .and(
                    Expr::col(TargetName)
                        .is_not_null()
                        .and(Expr::col(TargetUnit).is_not_null())
                        .and(Expr::col(TargetDirection).is_not_null())
                        .and(Expr::col(TargetBaseline).is_not_null())
                        .and(Expr::col(TargetValue).is_not_null()),
                )
                .and(Expr::col(DeciderPersonId).is_null())
                .or(Expr::col(Kind)
                    .eq("judgment")
                    .and(
                        Expr::col(TargetName)
                            .is_null()
                            .and(Expr::col(TargetUnit).is_null())
                            .and(Expr::col(TargetDirection).is_null())
                            .and(Expr::col(TargetBaseline).is_null())
                            .and(Expr::col(TargetValue).is_null()),
                    )
                    .and(Expr::col(DeciderPersonId).is_not_null()))
                .or(Expr::col(Kind)
                    .eq("pass_fail")
                    .and(
                        Expr::col(TargetName)
                            .is_null()
                            .and(Expr::col(TargetUnit).is_null())
                            .and(Expr::col(TargetDirection).is_null())
                            .and(Expr::col(TargetBaseline).is_null())
                            .and(Expr::col(TargetValue).is_null()),
                    )
                    .and(Expr::col(DeciderPersonId).is_null())),
        ));
}

fn spend_report() -> TableCreateStatement {
    use SpaceGoalSpendReport::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(GoalId))
        .col(uuid(AgentId))
        .col(uuid(SponsorPersonId))
        .col(double(Amount))
        .col(big_integer_null(PeriodNumber))
        .col(double_null(PeriodAmount))
        .col(double_null(UnsplitAmount))
        .col(text(Unit))
        .col(text(UnitKey))
        .col(text(Basis))
        .col(timestamp_with_time_zone(AsOf))
        .col(uuid_null(RoundId))
        .col(uuid_null(CheckpointId))
        .col(timestamp_with_time_zone(CreatedAt))
        .foreign_key(&mut composite_fk(
            "space_goal_spend_report_tenant_id_space_id_goal_id_fkey",
            SpaceGoalSpendReport::Table,
            (TenantId, SpaceId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_spend_report_tenant_id_sponsor_person_id_fkey",
            SpaceGoalSpendReport::Table,
            (TenantId, SponsorPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .check((
            "space_goal_spend_report_amount_check",
            Expr::col(Amount).gte(0),
        ))
        .check((
            "space_goal_spend_report_period_number_check",
            Expr::col(PeriodNumber).gte(1),
        ))
        .check((
            "space_goal_spend_report_period_amount_check",
            Expr::col(PeriodAmount).gte(0),
        ))
        .check((
            "space_goal_spend_report_unsplit_amount_check",
            Expr::col(UnsplitAmount).gte(0),
        ))
        .check((
            "space_goal_spend_report_unit_check",
            length(Unit).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_spend_report_basis_check",
            Expr::col(Basis).is_in(["metered", "estimated", "subscription_share"]),
        ))
        .to_owned()
}

async fn create_spend_reports(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager.create_table(spend_report()).await?;
    manager
        .create_index(index(
            "space_goal_spend_report_tenant_id_goal_id_agent_id_as_of_idx",
            SpaceGoalSpendReport::Table,
            [
                SpaceGoalSpendReport::TenantId,
                SpaceGoalSpendReport::GoalId,
                SpaceGoalSpendReport::AgentId,
                SpaceGoalSpendReport::AsOf,
            ],
        ))
        .await?;
    Ok(())
}

fn period() -> TableCreateStatement {
    use SpaceGoalPeriod::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(GoalId))
        .col(big_integer(Number))
        .col(timestamp_with_time_zone(StartsAt))
        .col(timestamp_with_time_zone(DueAt))
        .col(timestamp_with_time_zone(MissingAt))
        .col(text(Zone))
        .col(integer(DueDay))
        .col(text_null(Outcome))
        .col(text_null(Result))
        .col(timestamp_with_time_zone_null(EndedAt))
        .col(text_null(FinishState))
        .col(uuid_null(FinishedByPersonId))
        .col(text_null(FinishReason))
        .col(big_integer_null(TasksDone))
        .col(big_integer_null(TasksFailed))
        .col(big_integer_null(TasksOpen))
        .col(text_null(Health))
        .col(text_null(HealthReason))
        .col(timestamp_with_time_zone(CreatedAt))
        .check(("space_goal_period_number_check", Expr::col(Number).gte(1)))
        .check((
            "space_goal_period_due_day_check",
            Expr::col(DueDay).between(1, 31),
        ))
        .check((
            "space_goal_period_outcome_check",
            Expr::col(Outcome).is_in(["closed", "missing", "skipped", "ended"]),
        ))
        .check((
            "space_goal_period_finish_state_check",
            Expr::col(FinishState).is_in(["achieved", "dropped", "proposed"]),
        ))
        .check((
            "space_goal_period_health_check",
            Expr::col(Health).is_in([
                "off_track",
                "blocked_goal",
                "at_risk",
                "update_missing",
                "on_track",
                "proposed",
            ]),
        ))
        .to_owned();
    period_constraints(&mut table);
    table
}

fn period_constraints(table: &mut TableCreateStatement) {
    use SpaceGoalPeriod::*;
    table
        .index(
            Index::create()
                .name("space_goal_period_tenant_id_id_key")
                .unique()
                .col(TenantId)
                .col(Id),
        )
        .index(
            Index::create()
                .name("space_goal_period_goal_id_number_key")
                .unique()
                .col(GoalId)
                .col(Number),
        )
        .check((
            "space_goal_period_result_check",
            Expr::col(Result).is_in(["held", "failed", "update_missing"]),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_period_tenant_id_goal_id_fkey",
            Table,
            (TenantId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_period_tenant_id_finished_by_person_id_fkey",
            Table,
            (TenantId, FinishedByPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}
fn goal_update() -> TableCreateStatement {
    use SpaceGoalUpdate::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(GoalId))
        .col(uuid(PursuitId))
        .col(uuid(AgentId))
        .col(uuid(SponsorPersonId))
        .col(uuid(PeriodId))
        .col(text(Headline))
        .col(text(Health))
        .col(text_null(Plan))
        .col(json_binary(Verified))
        .col(text_null(Remaining))
        .col(text_null(Next))
        .col(boolean(Done))
        .col(text_null(StoppedReason))
        .col(uuid_null(SpendReportId))
        .col(json_binary(Answer))
        .col(timestamp_with_time_zone(CreatedAt))
        .to_owned();
    goal_update_constraints(&mut table);
    table
        .check((
            "space_goal_update_headline_check",
            length(Headline).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_update_health_check",
            Expr::col(Health).is_in(["on_track", "at_risk", "off_track"]),
        ))
        .check((
            "space_goal_update_stopped_reason_check",
            length(StoppedReason).between(1, TEXT_CEILING),
        ))
        .check((
            "space_goal_update_done_stopped_check",
            Expr::col(Done)
                .eq(false)
                .or(Expr::col(StoppedReason).is_null()),
        ));
    for (name, col) in [("plan", Plan), ("remaining", Remaining), ("next", Next)] {
        table.check((
            format!("space_goal_update_{name}_check"),
            length(col).between(1, TEXT_CEILING),
        ));
    }
    table
}
fn update_result() -> TableCreateStatement {
    use SpaceGoalUpdateResult::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(UpdateId))
        .col(uuid(TaskId))
        .col(big_integer(Version))
        .primary_key(
            Index::create()
                .name("space_goal_update_result_pkey")
                .col(UpdateId)
                .col(TaskId)
                .col(Version),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_goal_update_result_update_id_fkey")
                .from(Table, UpdateId)
                .to(SpaceGoalUpdate::Table, SpaceGoalUpdate::Id),
        )
        .check((
            "space_goal_update_result_version_check",
            Expr::col(Version).gte(1),
        ))
        .to_owned()
}

async fn create_goal_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_index(index(
            "space_goal_update_goal_id_created_at_id_idx",
            SpaceGoalUpdate::Table,
            [
                SpaceGoalUpdate::GoalId,
                SpaceGoalUpdate::CreatedAt,
                SpaceGoalUpdate::Id,
            ],
        ))
        .await?;
    create_goal_tenant_indexes(manager).await?;
    manager
        .create_index(index(
            "space_goal_round_pursuit_id_number_idx",
            SpaceGoalRound::Table,
            [SpaceGoalRound::PursuitId, SpaceGoalRound::Number],
        ))
        .await?;
    manager
        .create_index(index(
            "space_goal_tenant_id_owner_person_id_idx",
            SpaceGoal::Table,
            [SpaceGoal::TenantId, SpaceGoal::OwnerPersonId],
        ))
        .await?;
    manager
        .create_index(index(
            "space_goal_space_id_state_idx",
            SpaceGoal::Table,
            [SpaceGoal::SpaceId, SpaceGoal::State],
        ))
        .await?;
    manager
        .create_index(index(
            "space_goal_health_due_at_id_idx",
            SpaceGoal::Table,
            [SpaceGoal::HealthDueAt, SpaceGoal::Id],
        ))
        .await?;
    Ok(())
}

async fn create_goal_tenant_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_index(index(
            "space_goal_period_tenant_id_goal_id_number_idx",
            SpaceGoalPeriod::Table,
            [
                SpaceGoalPeriod::TenantId,
                SpaceGoalPeriod::GoalId,
                SpaceGoalPeriod::Number,
            ],
        ))
        .await?;
    manager
        .create_index(index(
            "space_goal_pursuit_tenant_id_goal_id_started_at_idx",
            SpaceGoalPursuit::Table,
            [
                SpaceGoalPursuit::TenantId,
                SpaceGoalPursuit::GoalId,
                SpaceGoalPursuit::StartedAt,
            ],
        ))
        .await?;
    manager
        .create_index(index(
            "space_goal_round_tenant_id_goal_id_number_idx",
            SpaceGoalRound::Table,
            [
                SpaceGoalRound::TenantId,
                SpaceGoalRound::GoalId,
                SpaceGoalRound::Number,
            ],
        ))
        .await?;
    Ok(())
}

fn goal_update_constraints(table: &mut TableCreateStatement) {
    use SpaceGoalUpdate::*;
    table
        .foreign_key(&mut composite_fk(
            "space_goal_update_tenant_id_goal_id_fkey",
            Table,
            (TenantId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_update_tenant_id_pursuit_id_fkey",
            Table,
            (TenantId, PursuitId),
            SpaceGoalPursuit::Table,
            (SpaceGoalPursuit::TenantId, SpaceGoalPursuit::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_update_tenant_id_period_id_fkey",
            Table,
            (TenantId, PeriodId),
            SpaceGoalPeriod::Table,
            (SpaceGoalPeriod::TenantId, SpaceGoalPeriod::Id),
        ));
}
