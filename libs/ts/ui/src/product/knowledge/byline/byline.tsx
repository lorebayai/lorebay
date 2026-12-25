"use client";

import { Check, X } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import {
  HarnessLogo,
  harnessNamedBy,
  resolveHarness,
} from "../../agents/harness-logo";
import { personInitials } from "../../shared/person-initials";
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
  initials?: string;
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
}

export interface BylineProps {
  author?: ProvenanceFact;
  approver?: ProvenanceFact;
  provenance: readonly ProvenanceRow[];
  proposer?: {
    actor: string;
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
    Array.from(actor.initials || actor.name)[0] ?? ""
  ).toLocaleUpperCase();
  return (
    <Tile
      size={size}
      tone={actorTints[actor.tint ?? 1]}
      letter={first}
      aria-hidden="true"
    />
  );
}

function actorName(actor: ProvenanceActor) {
  return (
    <>
      {actor.name}
      {actor.harness && (
        <>
          {" "}
          <HarnessLogo
            className={styles.harness}
            harness={actor.harness}
            namedBy={actor.name}
            presentation="nested"
          />
        </>
      )}
    </>
  );
}

function actorLabel({ name, harness }: ProvenanceActor) {
  return harness && !harnessNamedBy(name, harness)
    ? `${name} (${resolveHarness(harness).name})`
    : name;
}

function provenanceLabel(provenance: readonly ProvenanceRow[]) {
  return provenance
    .map(
      (row) =>
        `${row.label} ${actorLabel(row)}${row.forWhom ? ` for ${actorLabel(row.forWhom)}` : ""}${row.note ? `, ${row.note}` : ""}, ${row.date}`,
    )
    .join(" · ");
}

function ReadCount({
  activity,
  phone,
}: {
  activity: NonNullable<BylineProps["activity"]>;
  phone?: boolean;
}) {
  const count = activity.counts.reduce((total, value) => total + value, 0);
  const tasks = activity.readsInTasks;
  const label = `${String(count)} ${count === 1 ? "read" : "reads"}${tasks === undefined ? "" : ` in ${String(tasks)} ${tasks === 1 ? "task" : "tasks"}`}, last 14 days`;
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
          <strong>{count}</strong>
          <small>{!phone && "agent "}reads</small>
        </span>
        <DailyBars counts={activity.counts} variant="byline" />
        <VisuallyHidden>{label}</VisuallyHidden>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

export function Byline({
  author,
  approver,
  provenance,
  proposer,
  activity,
  phone,
  actions,
  defaultProvenanceOpen,
}: BylineProps) {
  if (author)
    return (
      <div className={styles.inline}>
        <span className={styles.inlineActor}>
          {face(author, "sm")}
          <span>{actorName(author)}</span>
        </span>
        <time dateTime={author.isoDate}>{author.date}</time>
      </div>
    );
  const visible = proposer
    ? {
        name: proposer.actor,
        agent: proposer.agent,
        harness: proposer.harness,
      }
    : (approver ?? provenance[0]);
  if (!visible && !activity && !actions) return null;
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
        <strong>{actorName(visible)}</strong>
        <small className={approver && !proposer ? styles.approval : undefined}>
          {proposer
            ? `Proposed ${proposer.age} ago`
            : approver
              ? `Approved ${approver.date}`
              : provenance[0]?.date}
        </small>
      </span>
    </>
  );
  const reads = activity && !proposer && (
    <ReadCount activity={activity} phone={phone} />
  );

  return (
    <div className={styles.byline} data-phone={phone || undefined}>
      {identity &&
        (provenance.length ? (
          <Popover
            presentation={phone ? "sheet" : "popover"}
            defaultOpen={defaultProvenanceOpen}
          >
            <PopoverTrigger className={styles.identity}>
              {identity}
              <VisuallyHidden> · {provenanceLabel(provenance)}</VisuallyHidden>
            </PopoverTrigger>
            <PopoverContent className={styles.provenance}>
              <div className={styles.provenanceHeader}>
                <PopoverTitle>Provenance</PopoverTitle>
                <PopoverClose
                  className={styles.provenanceClose}
                  render={<IconButton icon={X} label="Close provenance" />}
                />
              </div>
              <ul className={styles.provenanceFacts}>
                {provenance.map((row) => (
                  <li key={row.label}>
                    {face(row)}
                    <span>
                      <strong>
                        {row.label} {actorName(row)}
                      </strong>
                      {row.forWhom && (
                        <small className={styles.sponsor}>
                          {face(row.forWhom)} for {actorName(row.forWhom)}
                        </small>
                      )}
                      {row.note && <small>{row.note}</small>}
                      <small>{row.date}</small>
                    </span>
                  </li>
                ))}
              </ul>
            </PopoverContent>
          </Popover>
        ) : (
          <div className={styles.identity}>{identity}</div>
        ))}
      {actions ? (
        <div className={styles.tools}>
          {reads}
          <span className={styles.action}>{actions}</span>
        </div>
      ) : (
        reads
      )}
    </div>
  );
}
