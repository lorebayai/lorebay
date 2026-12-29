"use client";

import { useTranslations } from "#translator";
import { Check, X } from "lucide-react";
import type { ReactNode } from "react";
import type { Translate } from "../../../../messages";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import {
  HarnessLogo,
  harnessNamedBy,
  resolveHarness,
} from "../../agents/harness-logo";
import { personInitials } from "../../shared/person-initials";
import { personLabel } from "../../shared/person-label";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "../../../primitives/popover";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { Tile } from "../../../primitives/tile";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { DailyBars } from "../cover-numbers";
import styles from "./byline.module.css";

export interface ProvenanceActor {
  name: string;
  bareName?: string;
  initials?: string;
  /** True when the person has left or was removed from the organization. */
  former?: boolean;
  /** Set for an agent, whose tool may not be known. */
  agent?: boolean;
  harness?: string;
  tint?: 1 | 2 | 3;
}

export interface ProvenanceFact extends ProvenanceActor {
  date: string;
  isoDate?: string;
  forWhom?: ProvenanceActor;
  /** Shown under the name, such as how an approval was given. */
  note?: string;
}

export interface ProvenanceRow extends ProvenanceFact {
  label: string;
  action?: {
    label: string;
    onClick: () => void;
    disabled?: boolean;
  };
}

export interface BylineReviewDate {
  value?: string;
  label?: string;
  emptyLabel?: string;
  action?: {
    label: string;
    onClick: () => void;
    disabled?: boolean;
  };
}

export interface BylineProps {
  author?: ProvenanceFact;
  approver?: ProvenanceFact;
  putBack?: string;
  provenance: readonly ProvenanceRow[];
  reviewDate?: BylineReviewDate;
  detailsNote?: string;
  proposer?: {
    actor: string;
    bareName?: string;
    agent?: boolean;
    harness?: string;
    age: string;
    forWhom?: ProvenanceActor;
  };
  activity?: {
    counts?: readonly number[];
    totalReads?: number;
    days?: number;
    readsInTasks?: number;
    onOpen?: () => void;
  };
  phone?: boolean;
  actions?: ReactNode;
  defaultProvenanceOpen?: boolean;
}

const actorTints = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function face(actor: ProvenanceActor, size: "sm" | "md" = "md") {
  if (!actor.agent && !actor.harness) {
    return (
      <Avatar size={size} aria-hidden="true">
        <AvatarFallback>
          {actor.initials || personInitials(actor.name)}
        </AvatarFallback>
      </Avatar>
    );
  }
  const first = (
    Array.from(actor.initials || (actor.bareName ?? actor.name))[0] ?? ""
  ).toUpperCase();
  return (
    <Tile
      size={size}
      tone={actorTints[actor.tint ?? 1]}
      letter={first}
      aria-hidden="true"
    />
  );
}

function actorName(t: Translate, actor: ProvenanceActor) {
  return (
    <>
      <bdi>{personLabel(t, actor)}</bdi>
      {actor.harness && (
        <>
          {" "}
          <HarnessLogo
            className={styles.harness}
            harness={actor.harness}
            namedBy={actor.bareName ?? actor.name}
            presentation="nested"
          />
        </>
      )}
    </>
  );
}

function actorLabel(t: Translate, actor: ProvenanceActor) {
  const name = personLabel(t, actor);
  const { bareName, harness } = actor;
  return harness && !harnessNamedBy(bareName ?? actor.name, harness)
    ? `${name} (${resolveHarness(harness).name})`
    : name;
}

function provenanceLabel(t: Translate, provenance: readonly ProvenanceRow[]) {
  return provenance
    .map((row) =>
      t("ui.knowledge.byline.provenanceRow", {
        label: row.label,
        actor: actorLabel(t, row),
        hasSponsor: row.forWhom ? "yes" : "no",
        sponsor: row.forWhom ? actorLabel(t, row.forWhom) : "",
        hasNote: row.note ? "yes" : "no",
        note: row.note ?? "",
        date: row.date,
      }),
    )
    .join(" · ");
}

function readSummaryLabel(
  t: Translate,
  formats: ReturnType<typeof useFormats>,
  activity: NonNullable<BylineProps["activity"]>,
) {
  const count =
    activity.totalReads ??
    activity.counts?.reduce((total, value) => total + value, 0) ??
    0;
  const tasks = activity.readsInTasks;
  const days = activity.days;
  const formattedCount = formats.number(count);
  if (tasks === undefined) {
    return days !== undefined
      ? t("ui.knowledge.byline.readsSummaryDays", {
          number: count,
          count: formattedCount,
          days,
        })
      : t("ui.knowledge.byline.readsSummary", {
          number: count,
          count: formattedCount,
        });
  }
  return days !== undefined
    ? t("ui.knowledge.byline.readsInTasksSummaryDays", {
        number: count,
        count: formattedCount,
        taskNumber: tasks,
        taskCount: formats.number(tasks),
        days,
      })
    : t("ui.knowledge.byline.readsInTasksSummary", {
        number: count,
        count: formattedCount,
        taskNumber: tasks,
        taskCount: formats.number(tasks),
      });
}

function ReadCount({
  activity,
  phone,
}: {
  activity: NonNullable<BylineProps["activity"]>;
  phone?: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const count =
    activity.totalReads ??
    activity.counts?.reduce((total, value) => total + value, 0) ??
    0;
  const formattedCount = formats.number(count);
  const label = readSummaryLabel(t, formats, activity);
  const hasBars = Boolean(activity.counts && activity.counts.length > 0);
  const body = (
    <>
      <span
        className={styles.readCount}
        data-plain={hasBars ? undefined : ""}
        aria-hidden="true"
      >
        {t.rich(
          phone
            ? "ui.knowledge.byline.readsCount"
            : "ui.knowledge.byline.agentReadsCount",
          {
            number: count,
            count: formattedCount,
            strong: (chunks) => <strong>{chunks}</strong>,
            small: (chunks) => <small>{chunks}</small>,
          },
        )}
      </span>
      {hasBars && activity.counts && (
        <DailyBars counts={activity.counts} variant="byline" />
      )}
      <VisuallyHidden>{label}</VisuallyHidden>
    </>
  );
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <button
            type="button"
            className={styles.usage}
            onClick={activity.onOpen}
          />
        }
      >
        {body}
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

export function Byline({
  author,
  approver,
  putBack,
  provenance,
  reviewDate,
  detailsNote,
  proposer,
  activity,
  phone,
  actions,
  defaultProvenanceOpen,
}: BylineProps) {
  const t = useTranslations();
  const formats = useFormats();
  if (author)
    return (
      <div className={styles.inline}>
        <span className={styles.inlineActor}>
          {face(author, "sm")}
          <span>{actorName(t, author)}</span>
        </span>
        <time dateTime={author.isoDate}>{author.date}</time>
      </div>
    );
  const visible = proposer
    ? {
        name: proposer.actor,
        bareName: proposer.bareName,
        agent: proposer.agent,
        harness: proposer.harness,
      }
    : (approver ?? provenance[0]);
  if (!visible && !activity && !actions) return null;
  const onlyPutBack = Boolean(
    putBack && !approver && !proposer && provenance.length === 1,
  );
  const soleRow = onlyPutBack ? provenance[0] : undefined;
  const identity = visible && (
    <>
      <span
        className={styles.face}
        data-approved={Boolean(approver && !proposer) || undefined}
      >
        {face(visible)}
        {approver && !proposer && <Icon icon={Check} />}
      </span>
      <span className={styles.credit}>
        <strong>
          {soleRow ? (
            <>
              {soleRow.label} {actorName(t, visible)}
            </>
          ) : (
            actorName(t, visible)
          )}
        </strong>
        <small className={approver && !proposer ? styles.approval : undefined}>
          {proposer
            ? t("ui.knowledge.byline.proposedAgo", { age: proposer.age })
            : approver
              ? t("ui.knowledge.byline.approvedOn", { date: approver.date })
              : provenance[0]?.date}
        </small>
        {putBack && !proposer && !onlyPutBack && (
          <small
            className={styles.putBack}
            aria-hidden={provenance.length > 0 || undefined}
          >
            {putBack}
          </small>
        )}
      </span>
    </>
  );
  const inlineReads = activity?.onOpen && !proposer && (
    <ReadCount activity={activity} phone={phone} />
  );
  const detailReads =
    activity && !activity.onOpen && !proposer
      ? readSummaryLabel(t, formats, activity)
      : undefined;
  const hasDetails =
    provenance.length > 0 ||
    Boolean(reviewDate) ||
    Boolean(detailsNote) ||
    Boolean(detailReads);
  return (
    <div className={styles.byline} data-phone={phone || undefined}>
      {identity &&
        (hasDetails ? (
          <Popover
            presentation={phone ? "sheet" : "popover"}
            defaultOpen={defaultProvenanceOpen}
          >
            <PopoverTrigger className={styles.identity}>
              {identity}
              {!onlyPutBack && provenance.length > 0 && (
                <VisuallyHidden>
                  {" "}
                  · {provenanceLabel(t, provenance)}
                </VisuallyHidden>
              )}
            </PopoverTrigger>
            <PopoverContent className={styles.provenance}>
              <div className={styles.provenanceHeader}>
                <PopoverTitle>
                  {t("ui.knowledge.byline.provenanceTitle")}
                </PopoverTitle>
                <PopoverClose
                  className={styles.provenanceClose}
                  render={
                    <IconButton
                      icon={X}
                      label={t("ui.knowledge.byline.closeProvenance")}
                    />
                  }
                />
              </div>
              <ul className={styles.provenanceFacts}>
                {reviewDate && (
                  <li className={styles.detailRow}>
                    <span className={styles.detailValue}>
                      <strong>
                        {reviewDate.label ??
                          t("ui.knowledge.byline.reviewDate")}
                      </strong>
                      <small>
                        {reviewDate.value ??
                          reviewDate.emptyLabel ??
                          t("ui.knowledge.byline.noReviewDate")}
                      </small>
                    </span>
                    {reviewDate.action && (
                      <Button
                        variant="ghost"
                        size={phone ? "touch" : "sm"}
                        disabled={reviewDate.action.disabled}
                        onClick={reviewDate.action.onClick}
                      >
                        {reviewDate.action.label}
                      </Button>
                    )}
                  </li>
                )}
                {detailReads && (
                  <li className={styles.detailRow}>
                    <span className={styles.detailValue}>
                      <strong>
                        {t("ui.knowledge.byline.agentReadsLabel")}
                      </strong>
                      <small>{detailReads}</small>
                    </span>
                  </li>
                )}
                {detailsNote && (
                  <li className={styles.detailRow}>
                    <small>{detailsNote}</small>
                  </li>
                )}
                {provenance.map((row) => {
                  const sponsor = row.forWhom;
                  return (
                    <li
                      key={row.label}
                      className={row.action ? styles.detailRow : undefined}
                    >
                      {face(row)}
                      <span className={styles.detailValue}>
                        <strong>
                          {row.label} {actorName(t, row)}
                        </strong>
                        {sponsor && (
                          <small className={styles.sponsor}>
                            {face(sponsor)}{" "}
                            {t.rich("ui.knowledge.byline.forSponsor", {
                              actor: () => actorName(t, sponsor),
                            })}
                          </small>
                        )}
                        {row.note && <small>{row.note}</small>}
                        <small>{row.date}</small>
                      </span>
                      {row.action && (
                        <Button
                          variant="ghost"
                          size={phone ? "touch" : "sm"}
                          disabled={row.action.disabled}
                          onClick={row.action.onClick}
                        >
                          {row.action.label}
                        </Button>
                      )}
                    </li>
                  );
                })}
              </ul>
            </PopoverContent>
          </Popover>
        ) : (
          <div className={styles.identity}>{identity}</div>
        ))}
      {actions ? (
        <div className={styles.tools}>
          {inlineReads}
          <span className={styles.action}>{actions}</span>
        </div>
      ) : (
        inlineReads
      )}
    </div>
  );
}
