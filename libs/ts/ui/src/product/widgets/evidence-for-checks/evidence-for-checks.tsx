"use client";

import { personFirstName } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { CircleCheck, FileText, Link } from "lucide-react";
import { useState, type ReactNode } from "react";
import type { Translate } from "../../../../messages";
import { Icon } from "../../../icon";
import { CountStrip } from "../../../patterns/count-strip";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { cx } from "../../../styles/cx";
import {
  CheckPip,
  checkPipWords,
  type CheckPipItem,
} from "../../goals/check-pips";
import { ActorMark, type ActorIdentity } from "../../shared/actor-mark";
import { StatusLabel } from "../../shared/status-label";
import styles from "./evidence-for-checks.module.css";

const rowLimit = { S: 3, M: 5, L: 8, phone: 3 };
const orderValues = [
  "lacking-evidence-first",
  "by-goal",
  "nearest-deadline",
] as const;
const isolate = (text: string) => `\u2068${text}\u2069`;
const rank = {
  reported: 0,
  inaccessible: 0,
  missing: 1,
  unknown: 2,
  newer: 3,
  copy: 4,
  verified: 5,
} as const;

export function evidenceOrderOptions(t: Translate) {
  return [
    {
      value: orderValues[0],
      label: t("ui.fileWidgets.evidenceForChecks.orderLackingFirst"),
    },
    {
      value: orderValues[1],
      label: t("ui.fileWidgets.evidenceForChecks.orderByGoal"),
    },
    {
      value: orderValues[2],
      label: t("ui.fileWidgets.evidenceForChecks.orderNearestDeadline"),
    },
  ] as const;
}

export type EvidenceForChecksOrder = (typeof orderValues)[number];

export type EvidenceCheck = Omit<CheckPipItem, "by"> & {
  id: string;
  actor?: ActorIdentity;
};

export interface EvidenceGoal {
  id: string;
  name: string;
  spaceId: string;
  /** ISO calendar date. Goals without a date sort after dated goals. */
  deadline?: string;
  checks: readonly EvidenceCheck[];
}

type CheckRef = { goalId: string; checkId: string };

export type CheckEvidence = CheckRef &
  (
    | { state: "missing" }
    | ({
        name: string;
        kind: "file" | "link";
      } & (
        | { state: "reported" | "inaccessible" | "unknown" }
        | { state: "newer"; verifiedVersion: string; newerVersion: string }
        | { state: "copy"; copiedAsOf: string }
        | { state: "verified"; version: string; showVerified?: boolean }
      ))
  );

export type CheckEvidenceAccessReport = CheckRef & {
  reporter: { name: string };
  ask?: { name: string };
};

export type EvidenceForChecksProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "seeAll" | "footer" | "loadingPlaceholder"
> & {
  /** Active goals the reader can see, before applying the saved scope. */
  goals: readonly EvidenceGoal[];
  evidence: readonly CheckEvidence[];
  accessReports?: readonly CheckEvidenceAccessReport[];
  spaceId?: string;
  /** Saved Space IDs independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  order?: EvidenceForChecksOrder;
  defaultOrder?: EvidenceForChecksOrder;
  onOrderChange?: (order: EvidenceForChecksOrder) => void;
  hideMenu?: boolean;
  seeAll?:
    | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
    | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;
};

type Row = {
  goal: EvidenceGoal;
  check: EvidenceCheck;
  evidence?: CheckEvidence;
  access?: CheckEvidenceAccessReport;
  state: CheckEvidence["state"];
};

function indexByCheck<T extends CheckRef>(records: readonly T[]) {
  const byGoal = new Map<string, Map<string, T>>();
  for (const record of records) {
    let checks = byGoal.get(record.goalId);
    if (!checks) {
      checks = new Map();
      byGoal.set(record.goalId, checks);
    }
    checks.set(record.checkId, record);
  }
  return byGoal;
}

function firstName(name: string) {
  return personFirstName(name);
}

function evidenceWords(
  t: Translate,
  evidence?: CheckEvidence,
  access?: CheckEvidenceAccessReport,
): ReactNode[] {
  switch (evidence?.state) {
    case "reported": {
      const ask = access?.ask;
      return [
        access
          ? t.rich("ui.fileWidgets.cantOpen.personCantOpen", {
              person: () => <bdi>{firstName(access.reporter.name)}</bdi>,
            })
          : t("ui.fileWidgets.cantOpen.someoneCantOpen"),
        ...(ask
          ? [
              t.rich("ui.fileWidgets.cantOpen.askPerson", {
                person: () => <bdi>{firstName(ask.name)}</bdi>,
              }),
            ]
          : []),
      ];
    }
    case "inaccessible":
      return [t("ui.fileWidgets.evidenceForChecks.nobodyCanOpen")];
    case "unknown":
      return [t("ui.fileWidgets.cantOpen.accessUnknownSentence")];
    case "newer":
      return [
        t("ui.fileWidgets.evidenceForChecks.verifiedVersion", {
          version: evidence.verifiedVersion,
        }),
        t("ui.fileWidgets.evidenceForChecks.versionIsNewer", {
          version: evidence.newerVersion,
        }),
      ];
    case "copy":
      return [
        t("ui.fileWidgets.evidenceForChecks.copyAsOf", {
          date: evidence.copiedAsOf,
        }),
      ];
    case "verified":
      return [
        evidence.showVerified === false
          ? evidence.version
          : t("ui.fileWidgets.evidenceForChecks.verifiedVersion", {
              version: evidence.version,
            }),
      ];
    default:
      return [t("ui.fileWidgets.evidenceForChecks.noEvidenceLinked")];
  }
}

function byDeadline(a: Row, b: Row) {
  const first = a.goal.deadline;
  const second = b.goal.deadline;
  if (first === second) return 0;
  if (first === undefined) return 1;
  if (second === undefined) return -1;
  return first < second ? -1 : 1;
}

function EvidenceRow({
  row: { goal, check, evidence, access, state },
  size,
}: {
  row: Row;
  size: NonNullable<EvidenceForChecksProps["size"]>;
}) {
  const t = useTranslations();
  const words = evidenceWords(t, evidence, access);
  const hasDetails = size === "M" || size === "L";
  return (
    <li className={styles.rowSlot}>
      <div className={styles.row}>
        <CheckPip
          className={styles.pip}
          state={check.state}
          aria-label={checkPipWords(t, { ...check, by: check.actor?.name })}
        />
        <div className={styles.rowBody}>
          <p className={styles.check}>
            <span>{check.key}</span> {check.text}
          </p>
          <p
            className={styles.evidence}
            data-gap={rank[state] < 2 || undefined}
          >
            <span className={styles.parts}>
              {evidence && evidence.state !== "missing" && (
                <span>
                  <Icon
                    className={styles.sourceIcon}
                    icon={evidence.kind === "link" ? Link : FileText}
                  />
                  {evidence.name}
                </span>
              )}
              {words.map((word, index) => (
                <span key={index}>{word}</span>
              ))}
            </span>
          </p>
          {size === "L" && (
            <div className={styles.goal}>
              {goal.name}
              <span
                className={styles.goalPips}
                role="group"
                aria-label={t(
                  "ui.fileWidgets.evidenceForChecks.goalChecksLabel",
                  {
                    goal: isolate(goal.name),
                  },
                )}
              >
                {goal.checks.map((item) => (
                  <CheckPip
                    key={item.id}
                    size="sm"
                    state={item.state}
                    aria-label={t(
                      "ui.fileWidgets.evidenceForChecks.checkPipLabel",
                      {
                        key: item.key,
                        text: isolate(item.text),
                        state: checkPipWords(t, {
                          ...item,
                          by: item.actor?.name,
                        }),
                      },
                    )}
                  />
                ))}
              </span>
            </div>
          )}
        </div>
        {hasDetails && (
          <div className={styles.details}>
            {rank[state] === 0 && (
              <StatusLabel object="file" state="cant-open" />
            )}
            {check.actor && (
              <ActorMark
                className={styles.actor}
                title={check.actor.name}
                actor={{ ...check.actor, name: firstName(check.actor.name) }}
              />
            )}
          </div>
        )}
      </div>
    </li>
  );
}

function hasCoveredEvidence({ state }: Row) {
  return rank[state] >= rank.newer;
}

function EvidenceSummary({ rows }: { rows: readonly Row[] }) {
  const t = useTranslations();
  const inaccessible = rows.filter(({ state }) => rank[state] === 0).length;
  const missing = rows.filter(({ state }) => state === "missing").length;
  const unknown = rows.filter(({ state }) => state === "unknown").length;
  return (
    <CountStrip
      name={t("ui.fileWidgets.evidenceForChecks.summaryName")}
      by="state"
      cap={Number.POSITIVE_INFINITY}
      items={[
        {
          id: "inaccessible",
          label: t("ui.fileWidgets.evidenceForChecks.countInaccessible"),
          count: inaccessible,
          tone: "danger",
          loud: true,
        },
        {
          id: "missing",
          label: t("ui.fileWidgets.evidenceForChecks.countMissing"),
          count: missing,
          tone: "neutral",
        },
        {
          id: "unknown",
          label: t("ui.fileWidgets.cantOpen.accessUnknown"),
          count: unknown,
          tone: "neutral",
        },
        {
          id: "covered",
          label: t("ui.fileWidgets.evidenceForChecks.countCovered"),
          count: rows.filter(hasCoveredEvidence).length,
          tone: "success",
        },
      ]}
    />
  );
}

export function EvidenceForChecks({
  goals,
  evidence,
  accessReports = [],
  spaceId,
  scopeIds,
  order,
  defaultOrder = "lacking-evidence-first",
  onOrderChange,
  hideMenu,
  seeAll,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: EvidenceForChecksProps) {
  const t = useTranslations();
  const orders = evidenceOrderOptions(t);
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const boardOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const byEvidence = indexByCheck(evidence);
  const byAccess = indexByCheck(accessReports);
  const rows: Row[] = goals
    .filter((goal) =>
      spaceId === undefined
        ? !scopeIds?.length || scopeIds.includes(goal.spaceId)
        : goal.spaceId === spaceId,
    )
    .flatMap((goal) =>
      goal.checks.map((check) => {
        const finding = byEvidence.get(goal.id)?.get(check.id);
        return {
          goal,
          check,
          evidence: finding,
          access: byAccess.get(goal.id)?.get(check.id),
          state: finding?.state ?? "missing",
        };
      }),
    );

  if (activeOrder !== "by-goal") {
    rows.sort(
      (a, b) =>
        (activeOrder === "lacking-evidence-first"
          ? rank[a.state] - rank[b.state]
          : 0) || byDeadline(a, b),
    );
  }

  const covered = rows.length > 0 && rows.every(hasCoveredEvidence);
  const staleCovered = state?.kind === "stale" && covered;
  const emptyMessage = covered
    ? t("ui.fileWidgets.evidenceForChecks.allCovered")
    : t("ui.fileWidgets.evidenceForChecks.empty");
  const message =
    state?.kind === "empty" ? (state.message ?? emptyMessage) : emptyMessage;
  const empty = {
    kind: "empty",
    message,
    content: (
      <div className={styles.empty}>
        <span className={styles.emptyPips} aria-hidden="true">
          <CheckPip state="unchecked" />
          <CheckPip state="unchecked" />
          <CheckPip state="unchecked" />
        </span>
        <p>{message}</p>
      </div>
    ),
  } as const;
  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : !staleCovered &&
            (rows.length === 0 || covered) &&
            (!state || state.kind === "ready" || state.kind === "stale")
          ? empty
          : state;
  const showRows =
    !frameState ||
    frameState.kind === "ready" ||
    (frameState.kind === "stale" && !covered);

  return (
    <WidgetFrame
      {...frameProps}
      className={cx(styles.frame, className)}
      cardClassName={cx(styles.card, cardClassName)}
      title={t("ui.fileWidgets.evidenceForChecks.title")}
      icon={CircleCheck}
      size={size}
      state={frameState}
      seeAll={
        showRows && seeAll
          ? {
              ...seeAll,
              label: t("ui.fileWidgets.evidenceForChecks.seeAllInFiles"),
            }
          : undefined
      }
      menu={
        hideMenu
          ? undefined
          : {
              ...menu,
              order: {
                value: activeOrder,
                options: orders,
                onChange(value) {
                  const next = orders.find(
                    (option) => option.value === value,
                  )?.value;
                  if (!next) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
      }
    >
      {staleCovered && empty.content}
      {showRows && (
        <div className={styles.body}>
          {size !== "phone" && <EvidenceSummary rows={rows} />}
          <ul
            className={styles.rows}
            role="list"
            aria-label={t("ui.fileWidgets.evidenceForChecks.rowsLabel")}
            data-size={size}
          >
            {rows.slice(0, rowLimit[size]).map((row) => (
              <EvidenceRow
                key={`${String(row.goal.id.length)}:${row.goal.id}${row.check.id}`}
                row={row}
                size={size}
              />
            ))}
          </ul>
        </div>
      )}
    </WidgetFrame>
  );
}
