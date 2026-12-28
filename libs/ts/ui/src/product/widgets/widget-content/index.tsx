"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import { Figure } from "@lorebay/ui/figure";
import { formats, useFormats } from "@lorebay/ui/format";
import type { HarnessLogo } from "@lorebay/ui/harness-logo";
import { personInitials } from "@lorebay/ui/person-initials";
import { useState, type ComponentProps, type ReactNode } from "react";
import records from "./records.module.css";
import css from "./widget-content.module.css";

export const widgetTint = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export type HomeSpace = {
  id: string;
  name: string;
  href: string;
  tint?: 1 | 2 | 3;
  icon?: string;
};

export type HomeAgent = {
  id: string;
  name: string;
  href?: string;
  space: string;
  /** Every space the agent works in, for filters; `space` is the one its row shows. */
  spaceIds?: readonly string[];
  harness: ComponentProps<typeof HarnessLogo>["harness"];
  tint: 1 | 2 | 3;
  state: "Waiting" | "Quiet" | "Failed" | "Working" | "Idle";
  task?: { title: string; update: string; step: number; total: number };
  spendLabel?: string;
  recentActivity?: number;
  spendToday?: number;
  vendor?: string;
  connection?: string;
  requestId?: string;
};

export type HomeGoal = {
  id?: string;
  key: string;
  name: string;
  space: string;
  state: string;
  agent?: string;
  owner?: string;
  ownerId?: string;
  passed: number;
  total: number;
  due?: string;
  checks?: readonly { state: string }[];
  reason?: string;
  history?: readonly { id: string; label: string; health?: string | null }[];
  joinPrompt?: string;
};

export type HomeContributor = {
  name: string;
  href?: string;
  initial?: string;
  harness?: HomeAgent["harness"];
  tint?: HomeAgent["tint"];
};

export type HomeChange = {
  space: string;
  parts: readonly number[];
  people?: readonly HomeContributor[];
};

export type OpenRecord = (
  title: string,
  detail?: string,
  href?: string,
  linkLabel?: string,
) => void;

export type WidgetRequest = {
  id: string;
  kind: "Question" | "Approval" | "Review" | "Goal decision";
  target: { objectKey?: string; href: string; spaceId: string; title: string };
  question: string;
  due?: number;
  minutes: number;
  blocking?: boolean;
  meanwhile?: string;
};

export { requestAddress } from "./request-address";

export function healthWords(t: Translate): Record<string, string> {
  return {
    off: t("ui.widgets.healthWords.offTrack"),
    risk: t("ui.widgets.healthWords.atRisk"),
    on: t("ui.widgets.healthWords.onTrack"),
    missing: t("ui.widgets.healthWords.updateMissing"),
    blocked: t("ui.widgets.healthWords.blocked"),
    noagent: t("ui.widgets.healthWords.new"),
    achieved: t("ui.widgets.healthWords.achieved"),
    proposed: t("ui.widgets.healthWords.proposed"),
  };
}

export type WidgetContentProps = {
  spaces: readonly HomeSpace[];
  contributors: Readonly<Record<string, HomeContributor>>;
  order?: string;
  filters?: Readonly<Record<string, string>>;
  size: "S" | "M" | "L";
  phone: boolean;
  preview?: boolean;
  scope?: readonly string[];
  visibleSpaces?: readonly string[];
  goals?: readonly HomeGoal[];
  followAlong?: boolean;
  fullList?: boolean;
  resultReview?: "accepted" | "returned" | "declined" | "delivered";
  readOnly?: boolean;
  offline?: boolean;
  waiting?: readonly Pick<
    WidgetRequest,
    "id" | "kind" | "target" | "due" | "question"
  >[];
  onOpen: OpenRecord;
  onHide?: () => void;
};
export type Row = {
  id: string;
  title: ReactNode;
  note?: ReactNode;
  icon?: ReactNode;
  mark?: ReactNode;
  open?: () => void;
  expanded?: boolean;
};

export const minute = 60_000;
export const day = 86_400_000;
export function date(locale: string) {
  const formatter = formats(locale, "UTC");
  return {
    format: (value: string | number | Date) => formatter.monthDay(value),
  };
}
export function dueWords(t: Translate): Record<WidgetRequest["kind"], string> {
  return {
    Question: t("ui.widgets.dueWords.question"),
    Approval: t("ui.widgets.dueWords.approval"),
    Review: t("ui.widgets.dueWords.review"),
    "Goal decision": t("ui.widgets.dueWords.goalDecision"),
  };
}
export const sizeLimit = { S: 3, M: 5, L: 8 } as const;

export function spacePath(spaces: readonly HomeSpace[], id?: string) {
  return spaces.find((space) => space.id === id)?.href ?? "/spaces";
}
export function inScope(
  scope: readonly string[] | undefined,
  space: string | undefined,
) {
  return !scope || (space !== undefined && scope.includes(space));
}

export function Pages<T>({
  records,
  limit = 8,
  children,
}: {
  records: readonly T[];
  limit?: number;
  children: (records: readonly T[]) => ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const [selected, setSelected] = useState(0);
  const max = Math.max(0, Math.ceil(records.length / limit) - 1);
  const page = Math.min(selected, max);
  return (
    <>
      {children(records.slice(page * limit, (page + 1) * limit))}
      {max > 0 && (
        <nav
          className={css.pagination}
          aria-label={t("ui.widgets.pages.label")}
        >
          <Button
            variant="ghost"
            size="sm"
            disabled={page === 0}
            onClick={() => {
              setSelected(page - 1);
            }}
          >
            {t("ui.widgets.pages.previous")}
          </Button>
          <span>
            {t("ui.widgets.pages.position", {
              current: format.number(page + 1),
              total: format.number(max + 1),
            })}
          </span>
          <Button
            variant="ghost"
            size="sm"
            disabled={page === max}
            onClick={() => {
              setSelected(page + 1);
            }}
          >
            {t("ui.widgets.pages.next")}
          </Button>
        </nav>
      )}
    </>
  );
}

export function Empty({ name, message }: { name: string; message: string }) {
  return <Figure name={name} state={{ kind: "empty", message }} />;
}

export function WidgetBody({
  kind,
  phone,
  preview,
  children,
}: {
  kind?: string;
  phone?: boolean;
  preview?: boolean;
  children: ReactNode;
}) {
  return (
    <div
      className={css.content}
      data-secondary={kind}
      data-phone={phone || undefined}
      data-preview={preview || undefined}
    >
      {children}
    </div>
  );
}

export function RequestCounts({
  counts,
}: {
  counts: readonly { label: string; count: number }[];
}) {
  const t = useTranslations();
  const format = useFormats();
  const visible = counts.filter(({ count }) => count > 0);
  const highest = Math.max(1, ...visible.map(({ count }) => count));
  return (
    <div
      className={records.requestCounts}
      role="group"
      aria-label={t("ui.widgets.requestCounts.label")}
    >
      {visible.map(({ label, count }) => (
        <span className={records.requestCount} key={label}>
          <span
            className={records.requestCountBar}
            aria-hidden="true"
            style={{ inlineSize: `${String((4 * count) / highest)}em` }}
          />
          <span>
            <strong>{format.number(count)}</strong> {label}
          </span>
        </span>
      ))}
    </div>
  );
}

export function Rows({
  rows,
  preview,
  tiles,
  inlineMarks,
}: {
  rows: readonly Row[];
  preview?: boolean;
  tiles?: boolean;
  inlineMarks?: boolean;
}) {
  return (
    <ul
      className={css.rows}
      data-tiles={tiles || undefined}
      data-inline-marks={inlineMarks || undefined}
    >
      {rows.map(({ id, title, note, icon, mark, open, expanded }) => {
        const contents = (
          <>
            {icon && <span className={css.rowIcon}>{icon}</span>}
            <span className={css.rowWords}>
              <strong dir="auto">{title}</strong>
              {note && (
                <span className={css.note} dir="auto">
                  {note}
                </span>
              )}
            </span>
            {mark && <span className={css.rowMark}>{mark}</span>}
          </>
        );
        return (
          <li key={id}>
            {open && !preview ? (
              <button
                className={css.row}
                type="button"
                aria-expanded={expanded}
                onClick={open}
              >
                {contents}
              </button>
            ) : (
              <div className={css.row}>{contents}</div>
            )}
          </li>
        );
      })}
    </ul>
  );
}

export function Person({
  name,
  contributors,
}: {
  name: string;
  contributors: WidgetContentProps["contributors"];
}) {
  const record = contributors[name];
  return (
    <span className={css.identity}>
      <Avatar aria-hidden="true" size="sm">
        <AvatarFallback>
          {(record?.initial ?? personInitials(name, 1)).toUpperCase()}
        </AvatarFallback>
      </Avatar>
      <span>{record?.name ?? name}</span>
    </span>
  );
}

export function Agent({
  name,
  contributors,
}: {
  name: string;
  contributors: WidgetContentProps["contributors"];
}) {
  const record = contributors[name];
  return (
    <AgentMark
      name={name}
      tone={record?.tint && widgetTint[record.tint]}
      harness={record?.harness}
      nested
    />
  );
}

export function Count({ value, label }: { value: ReactNode; label: string }) {
  return (
    <p className={css.count}>
      <strong>{value}</strong>
      <span>{label}</span>
    </p>
  );
}
