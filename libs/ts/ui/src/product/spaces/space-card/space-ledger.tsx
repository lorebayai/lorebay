"use client";

import { useTranslations } from "#translator";
import { Card } from "../../../primitives/card";
import { Skeleton } from "../../../primitives/skeleton";
import type { ReactNode } from "react";
import type { DirectorySpace } from "./space-directory-model";

export interface SpaceLedgerProps {
  spaces: readonly DirectorySpace[];
  portfolio: readonly DirectorySpace[];
  loading?: boolean;
  showOverview?: boolean;
  showFilters?: boolean;
  showPeopleFaces?: boolean;
  /** False where Goals aren't shown: the ledger then says nothing about them. */
  showGoals?: boolean;
  controls?: ReactNode;
  pager?: ReactNode;
  title: string;
  onOpen: (space: DirectorySpace) => void;
}
import {
  HealthFigure,
  PeopleFacts,
  PortfolioFigure,
  SpaceHolding,
  SpaceIdentity,
  SpaceSignal,
} from "./space-directory-parts";
import css from "./space-ledger.module.css";

function LedgerHeadings({
  hasHealth,
  hasKnowledge,
}: {
  hasHealth: boolean;
  hasKnowledge: boolean;
}) {
  const t = useTranslations();
  return (
    <div className={css.headings} aria-hidden="true">
      <span>{t("ui.spaces.ledger.space")}</span>
      <span>
        {hasHealth
          ? hasKnowledge
            ? t("ui.spaces.ledger.goalsAndKnowledge")
            : t("ui.spaces.ledger.goalHealth")
          : t("ui.spaces.ledger.knowledge")}
      </span>
      <span>{t("ui.spaces.ledger.peopleAndAgents")}</span>
    </div>
  );
}

function LoadingLedger({
  title,
  showOverview = true,
  showFilters = true,
  showFaces = true,
  showGoals = true,
}: Pick<SpaceLedgerProps, "title" | "showOverview" | "showGoals"> & {
  showFilters?: boolean;
  showFaces?: boolean;
}) {
  return (
    <div className={css.layout} aria-busy="true">
      {showOverview &&
        showGoals &&
        (showFilters ? (
          <div className={css.loadingOverview} aria-hidden="true">
            <div className={css.loadingLines}>
              <Skeleton className={css.loadingTakeaway} />
              <Skeleton className={css.loadingShortLine} />
            </div>
            <Skeleton className={css.loadingSummary} />
          </div>
        ) : (
          <div className={css.loadingOverview} data-solo="" aria-hidden="true">
            <div className={css.loadingLines}>
              <Skeleton className={css.loadingTakeaway} />
              <Skeleton className={css.loadingTakeawaySecondLine} />
            </div>
          </div>
        ))}
      <div className={css.loadingControls} aria-hidden="true">
        <Skeleton
          className={css.loadingSearch}
          shape="block"
          data-solo={!showFilters || undefined}
        />
        {showFilters && (
          <Skeleton className={css.loadingFilters} shape="block" />
        )}
      </div>
      <section className={css.section} aria-label={title}>
        <h2 className={css.title}>{title}</h2>
        <Card size="tight">
          <LedgerHeadings hasHealth={showGoals} hasKnowledge={!showGoals} />
          <div aria-hidden="true">
            {["first", "second", "third"].map((row) => (
              <div className={css.row} key={row}>
                <div className={css.loadingIdentity}>
                  <Skeleton className={css.loadingTile} shape="block" />
                  <div className={css.loadingLines}>
                    <Skeleton className={css.loadingName} />
                    <Skeleton />
                  </div>
                </div>
                <div className={css.loadingLines}>
                  {showFilters && (
                    <Skeleton className={css.loadingBar} shape="block" />
                  )}
                  <Skeleton className={css.loadingShortLine} />
                </div>
                <div
                  className={css.loadingPeople}
                  data-solo={!showFaces || undefined}
                >
                  {showFaces && (
                    <>
                      <Skeleton shape="circle" />
                      <Skeleton shape="circle" />
                      <Skeleton shape="circle" />
                    </>
                  )}
                  <Skeleton className={css.loadingPeopleCount} />
                </div>
              </div>
            ))}
          </div>
        </Card>
      </section>
    </div>
  );
}

export function SpaceLedger({
  spaces,
  portfolio,
  loading,
  showOverview,
  showFilters = true,
  showPeopleFaces = true,
  showGoals = true,
  controls,
  pager,
  title,
  onOpen,
}: SpaceLedgerProps) {
  if (loading)
    return (
      <LoadingLedger
        title={title}
        showOverview={showOverview}
        showFilters={showFilters}
        showFaces={showPeopleFaces}
        showGoals={showGoals}
      />
    );

  const showsHealth = (space: DirectorySpace) =>
    showGoals && (space.goalCount ?? space.goals.length) > 0;
  return (
    <div className={css.layout}>
      {showOverview && showGoals && <PortfolioFigure spaces={portfolio} />}
      {controls}
      {spaces.length > 0 && (
        <section className={css.section} aria-label={title}>
          <h2 className={css.title}>{title}</h2>
          <Card size="tight">
            <LedgerHeadings
              hasHealth={spaces.some(showsHealth)}
              hasKnowledge={spaces.some((space) => !showsHealth(space))}
            />
            <ul className={css.rows} role="list">
              {spaces.map((space) => (
                <li className={css.row} key={space.id}>
                  <div className={css.identity}>
                    <SpaceIdentity space={space} onOpen={onOpen} />
                    <SpaceSignal space={space} />
                  </div>
                  <div className={css.health}>
                    {showsHealth(space) ? (
                      <HealthFigure
                        goals={space.goals}
                        total={space.goalCount}
                        mode="bar"
                      />
                    ) : (
                      <SpaceHolding space={space} />
                    )}
                  </div>
                  <PeopleFacts space={space} faces className={css.people} />
                </li>
              ))}
            </ul>
          </Card>
          {pager}
        </section>
      )}
    </div>
  );
}
