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
  /** A sentence naming who changed the text before approving it. */
  edited?: string;
}

export interface ProvenanceRow extends ProvenanceFact {
  label: string;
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
  proposer?: {
    actor: string;
    bareName?: string;
    agent?: boolean;
    harness?: string;
    age: string;
    forWhom?: ProvenanceActor;
  };
  activity?: {
    counts: readonly number[];
    readsInTasks?: number;
    onOpen: () => void;
  };
  phone?: boolean;
  actions?: ReactNode;
  defaultProvenanceOpen?: boolean;
  compact?: boolean;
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
  const first = personInitials(
    actor.initials || (actor.bareName ?? actor.name),
    1,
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
    .flatMap((row) => [
      t("ui.knowledgeParts.byline.provenanceRow", {
        label: row.label,
        actor: actorLabel(t, row),
        hasSponsor: row.forWhom ? "yes" : "no",
        sponsor: row.forWhom ? actorLabel(t, row.forWhom) : "",
        hasNote: row.note ? "yes" : "no",
        note: row.note ?? "",
        date: row.date,
      }),
      ...(row.edited ? [row.edited] : []),
    ])
    .join(" · ");
}

export function ReadCount({
  activity,
  phone,
  chart = true,
}: {
  activity: NonNullable<BylineProps["activity"]>;
  phone?: boolean;
  chart?: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const count = activity.counts.reduce((total, value) => total + value, 0);
  const tasks = activity.readsInTasks;
  const formattedCount = formats.number(count);
  const label =
    tasks === undefined
      ? t("ui.knowledgeParts.byline.readsSummary", {
          number: count,
          count: formattedCount,
        })
      : t("ui.knowledgeParts.byline.readsInTasksSummary", {
          number: count,
          count: formattedCount,
          taskNumber: tasks,
          taskCount: formats.number(tasks),
        });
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
        <span className={styles.readCount} aria-hidden="true">
          {t.rich(
            phone
              ? "ui.knowledgeParts.byline.readsCount"
              : "ui.knowledgeParts.byline.agentReadsCount",
            {
              number: count,
              count: formattedCount,
              strong: (chunks) => <strong>{chunks}</strong>,
              small: (chunks) => <small>{chunks}</small>,
            },
          )}
        </span>
        {chart && <DailyBars counts={activity.counts} variant="byline" />}
        <VisuallyHidden>{label}</VisuallyHidden>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

export function ProvenanceDetails({
  rows,
  phone,
}: {
  rows: readonly ProvenanceRow[];
  phone?: boolean;
}) {
  const t = useTranslations();
  return (
    <ul className={styles.provenanceFacts}>
      {rows.map((row) => {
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
                  {t.rich("ui.knowledgeParts.byline.forSponsor", {
                    actor: () => actorName(t, sponsor),
                  })}
                </small>
              )}
              {row.note && <small>{row.note}</small>}
              {row.edited && <small>{row.edited}</small>}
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
  );
}

export function Byline({
  author,
  approver,
  putBack,
  provenance,
  proposer,
  activity,
  phone,
  actions,
  defaultProvenanceOpen,
  compact,
}: BylineProps) {
  const t = useTranslations();
  if (author && !compact)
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
    : compact && putBack
      ? provenance.at(-1)
      : (approver ?? author ?? provenance[0]);
  if (compact) {
    const line = proposer
      ? t("ui.knowledgeParts.byline.proposedAgo", { age: proposer.age })
      : (putBack ??
        (approver
          ? t(
              phone
                ? "ui.knowledgeParts.byline.approvedByShort"
                : "ui.knowledgeParts.byline.approvedByOn",
              {
                name: personLabel(t, approver),
                date: approver.date,
              },
            )
          : author &&
            t("ui.knowledgeParts.byline.writtenByOn", {
              name: personLabel(t, author),
              date: author.date,
            })));
    return line && visible ? (
      <div className={styles.inline}>
        {face(visible, "sm")} <span>{line}</span>
        {actions}
        {visible === approver && approver.edited && (
          <span className={styles.edited}>{approver.edited}</span>
        )}
      </div>
    ) : (
      actions
    );
  }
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
            ? t("ui.knowledgeParts.byline.proposedAgo", { age: proposer.age })
            : approver
              ? t("ui.knowledgeParts.byline.approvedOn", {
                  date: approver.date,
                })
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
  const hasDetails = provenance.length > 0;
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
                  {t("ui.knowledgeParts.byline.provenanceTitle")}
                </PopoverTitle>
                <PopoverClose
                  className={styles.provenanceClose}
                  render={
                    <IconButton
                      icon={X}
                      label={t("ui.knowledgeParts.byline.closeProvenance")}
                    />
                  }
                />
              </div>
              <ProvenanceDetails rows={provenance} phone={phone} />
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
