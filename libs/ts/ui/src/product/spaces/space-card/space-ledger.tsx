"use client";

import { useTranslations } from "#translator";
import { ChevronRight, LockKeyhole } from "lucide-react";
import type { ReactNode } from "react";
import { Link } from "../../../primitives/link";
import { Skeleton } from "../../../primitives/skeleton";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import type { DirectorySpace } from "./space-directory-model";
import {
  ArchiveCredit,
  GoalHelpWords,
  PeopleFacts,
  SpaceTile,
  WaitingBadge,
} from "./space-directory-parts";
import css from "./space-ledger.module.css";

export interface SpaceLedgerShownFacts {
  peopleAndAgents?: boolean;
  about?: boolean;
}

export interface SpaceLedgerProps {
  spaces: readonly DirectorySpace[];
  loading?: boolean;
  /** False where Goals aren't shown: the ledger then says nothing about them. */
  showGoals?: boolean;
  shownFacts?: SpaceLedgerShownFacts;
  phone?: boolean;
  hideTitle?: boolean;
  controls?: ReactNode;
  pager?: ReactNode;
  trailingRow?: ReactNode;
  title: string;
  onOpen: (space: DirectorySpace) => void;
}

function LoadingLedger({
  title,
  hideTitle,
}: Pick<SpaceLedgerProps, "title" | "hideTitle">) {
  return (
    <div className={css.layout} aria-busy="true">
      <section className={css.section} aria-label={title}>
        {hideTitle ? (
          <VisuallyHidden render={<h2 />}>{title}</VisuallyHidden>
        ) : (
          <h2 className={css.title}>{title}</h2>
        )}
        <div className={css.list} aria-hidden="true">
          {["first", "second", "third"].map((row) => (
            <div className={css.row} key={row}>
              <div className={css.main}>
                <Skeleton className={css.loadingTile} shape="block" />
                <Skeleton className={css.loadingName} />
              </div>
              <Skeleton className={css.loadingEnd} />
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}

export function SpaceLedger({
  spaces,
  loading,
  showGoals = true,
  shownFacts,
  phone = false,
  hideTitle = false,
  controls,
  pager,
  trailingRow,
  title,
  onOpen,
}: SpaceLedgerProps) {
  const t = useTranslations();
  if (loading) return <LoadingLedger title={title} hideTitle={hideTitle} />;

  const showPeople = !phone && Boolean(shownFacts?.peopleAndAgents);
  const showAbout = !phone && Boolean(shownFacts?.about);
  const hasRows = spaces.length > 0 || Boolean(trailingRow);

  return (
    <div className={css.layout} data-phone={phone || undefined}>
      {controls}
      {hasRows && (
        <section className={css.section} aria-label={title}>
          {hideTitle ? (
            <VisuallyHidden render={<h2 />}>{title}</VisuallyHidden>
          ) : (
            <h2 className={css.title}>{title}</h2>
          )}
          <ul className={css.list} role="list">
            {spaces.map((space) => (
              <li className={css.row} key={space.id}>
                <div className={css.main}>
                  <SpaceTile space={space} />
                  <div className={css.nameBlock}>
                    <div className={css.nameLine}>
                      <h3 className={css.heading} dir="auto">
                        <Link
                          className={css.name}
                          variant="ink"
                          href={space.href}
                          onClick={(event) => {
                            if (
                              event.metaKey ||
                              event.altKey ||
                              event.shiftKey ||
                              event.ctrlKey
                            )
                              return;
                            event.preventDefault();
                            onOpen(space);
                          }}
                        >
                          <bdi>{space.name}</bdi>
                        </Link>
                      </h3>
                      {space.visibility === "Private" && !space.archived && (
                        <LockKeyhole
                          className={css.lock}
                          size={14}
                          role="img"
                          aria-label={t("ui.spaces.directory.private")}
                        />
                      )}
                    </div>
                    {!phone && space.archived && (
                      <ArchiveCredit space={space} />
                    )}
                    {showAbout && space.about && (
                      <p className={css.about} dir="auto">
                        {space.about}
                      </p>
                    )}
                  </div>
                </div>
                <div className={css.end}>
                  {showGoals && (
                    <GoalHelpWords goals={space.goals} phone={phone} />
                  )}
                  {showPeople && (
                    <PeopleFacts space={space} className={css.people} />
                  )}
                  <WaitingBadge count={space.waiting} />
                  <ChevronRight className={css.chevron} aria-hidden="true" />
                </div>
              </li>
            ))}
            {trailingRow}
          </ul>
          {pager}
        </section>
      )}
    </div>
  );
}
