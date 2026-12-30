import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Clock } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import type { Translate } from "../../../../messages";
import { useFormats, type Formats } from "../../../format";
import { Icon } from "../../../icon";
import { StackedBar } from "../../../patterns/stacked-bar";
import { Tag } from "../../../primitives/tag";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { partClassName } from "../../../styles/part-class-name";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import { resolveStatusLabel } from "../../shared/status-label/status-label";
import { CheckPipsTrack, type CheckPipState } from "../check-pips";
import styles from "./goal-status.module.css";

export type GoalStatusChecks = {
  passed: number;
  says?: number;
  failed: number;
  total: number;
  kind?: "checks" | "proposed" | "recurring";
};

export type GoalStatusData = {
  name: string;
  space?: string;
  due: string;
  state: StatusState<"goal">;
  checks: GoalStatusChecks;
  reason?: string;
  update?: string;
  note?: string;
  late?: string;
  waitingOnYou?: boolean;
  copy?: boolean;
};

export type GoalStatusProgressProps = {
  checks: GoalStatusChecks;
  /** Draws passed pips frozen, as a dropped goal's are. */
  frozen?: boolean;
};

export type GoalStatusProps = Omit<PartProps<"div">, "children"> & {
  goal: GoalStatusData;
};

function ratio(part: number, total: number) {
  return total > 0 ? Math.min(1, Math.max(0, part / total)) : 0;
}

function pace(fraction: number, today: number): "level" | "ahead" | "behind" {
  if (Math.abs(fraction - today) <= 0.1) return "level";
  return fraction > today ? "ahead" : "behind";
}

function checksName(
  t: Translate,
  formats: Formats,
  { passed, says = 0, failed, total, kind }: GoalStatusChecks,
  sentence = false,
) {
  if (kind === "proposed")
    return t(
      sentence
        ? "ui.goals.goalStatus.checksProposedBand"
        : "ui.goals.goalStatus.checksProposed",
      {
        number: total,
        count: formats.number(total),
      },
    );
  if (kind === "recurring")
    return t(
      sentence
        ? "ui.goals.goalStatus.checksRecurringBand"
        : "ui.goals.goalStatus.checksRecurring",
      {
        number: total,
        passed: formats.number(passed),
        total: formats.number(total),
      },
    );
  return t(
    sentence
      ? "ui.goals.goalStatus.checksProgressBand"
      : "ui.goals.goalStatus.checksProgress",
    {
      passed: formats.number(passed),
      total: formats.number(total),
      hasSays: says > 0 ? "yes" : "no",
      saysNumber: says,
      says: formats.number(says),
      hasFailed: failed > 0 ? "yes" : "no",
      failedNumber: failed,
      failed: formats.number(failed),
    },
  );
}

function checkStates(
  { passed, says = 0, failed, total, kind }: GoalStatusChecks,
  frozen: boolean,
): CheckPipState[] {
  const count = Math.max(0, total);
  if (kind === "proposed") return Array<CheckPipState>(count).fill("proposed");
  const states: CheckPipState[] = [
    ...Array<CheckPipState>(Math.max(0, passed)).fill(
      frozen ? "frozen" : "passed",
    ),
    ...Array<CheckPipState>(Math.max(0, says)).fill("says"),
    ...Array<CheckPipState>(Math.max(0, failed)).fill("failed"),
  ].slice(0, count);
  return [
    ...states,
    ...Array<CheckPipState>(count - states.length).fill("unchecked"),
  ];
}

function spendToday({ kind }: GoalStatusChecks, today: number | undefined) {
  return kind === "proposed" || kind === "recurring" ? undefined : today;
}

function TodayTick({ today, over }: { today?: number; over?: boolean }) {
  if (today === undefined) return null;
  return (
    <span
      className={styles.tick}
      data-over={over || undefined}
      style={{ insetInlineStart: `${String(ratio(today, 1) * 100)}%` }}
    />
  );
}

export function GoalStatusProgress({
  checks,
  frozen = false,
}: GoalStatusProgressProps) {
  const t = useTranslations();
  const formats = useFormats();
  return (
    <div
      className={styles.progress}
      role="img"
      aria-label={checksName(t, formats, checks)}
    >
      <CheckPipsTrack
        className={styles.pips}
        states={checkStates(checks, frozen)}
      />
      <span className={styles.fraction} aria-hidden="true" dir="auto">
        {checks.kind === "proposed"
          ? t("ui.goals.goalStatus.proposedCount", {
              number: checks.total,
              count: formats.number(checks.total),
            })
          : t("ui.goals.goalStatus.tally", {
              passed: formats.number(checks.passed),
              total: formats.number(checks.total),
            })}
      </span>
    </div>
  );
}

function GoalState({
  state,
  className,
}: {
  state: GoalStatusData["state"];
  className?: string;
}) {
  const t = useTranslations();
  if (state === "new") {
    return (
      <span className={partClassName(styles.newState, className)}>
        {resolveStatusLabel(t, { object: "goal", state })?.label}
      </span>
    );
  }
  return <StatusLabel object="goal" state={state} className={className} />;
}

function Metadata({
  goal,
  showLate = false,
}: {
  goal: GoalStatusData;
  showLate?: boolean;
}) {
  const t = useTranslations();
  return (
    <>
      {goal.space && (
        <>
          <bdi>{goal.space}</bdi>
          {" · "}
        </>
      )}
      {showLate && goal.late ? (
        <strong className={styles.late}>{goal.late}</strong>
      ) : (
        <span className={styles.due}>
          {t("ui.goals.goalStatus.due", { due: goal.due })}
        </span>
      )}
      {goal.waitingOnYou && (
        <>
          {" · "}
          {t("ui.goals.goalStatus.waitingOnYou")}
        </>
      )}
    </>
  );
}

function GoalUpdate({ update }: { update: string }) {
  return (
    <span className={styles.update}>
      <Icon icon={Clock} className={styles.clock} />
      <span dir="auto">{update}</span>
    </span>
  );
}

export function GoalStatus({
  goal,
  className,
  render,
  ...props
}: GoalStatusProps) {
  const t = useTranslations();
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.row, className),
        "data-variant": "row",
        "data-state": goal.state,
        children: (
          <>
            <div className={styles.rowLayout}>
              <InlineOverflow as="div" className={styles.rowHeading}>
                <span className={styles.rowName}>{goal.name}</span>
              </InlineOverflow>
              <div className={styles.rowStatus}>
                <GoalState state={goal.state} className={styles.rowState} />
                <GoalStatusProgress
                  checks={goal.checks}
                  frozen={goal.state === "dropped"}
                />
              </div>
              <div className={styles.rowDetails}>
                <small>
                  {goal.copy && (
                    <>
                      {t("ui.goals.goalStatus.demoCopy")}
                      {" · "}
                    </>
                  )}
                  <Metadata goal={goal} showLate />
                </small>
                {goal.reason && (
                  <small className={styles.reason} dir="auto">
                    {goal.reason}
                  </small>
                )}
                {goal.update && (
                  <small>
                    <GoalUpdate update={goal.update} />
                  </small>
                )}
                {goal.note && <small>{goal.note}</small>}
              </div>
            </div>
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export type GoalStatusBandProps = Omit<PartProps<"div">, "children"> & {
  goal: GoalStatusData & {
    key: string;
    budget?: { cap: number; used: number | null };
  };
  today?: { fraction: number; date: string };
};

const currencyOptions = {
  maximumFractionDigits: 2,
  minimumFractionDigits: 0,
} as const;

function Metric({
  name,
  label,
  value,
  start,
  end,
  scale,
  children,
}: {
  name: string;
  label: string;
  value: string;
  start?: string;
  end?: string;
  scale: number;
  children: ReactNode;
}) {
  return (
    <div className={styles.metric} role="img" aria-label={name}>
      <div className={styles.metricHeading} aria-hidden="true">
        <span>{label}</span>
        <b>{value}</b>
      </div>
      <div className={styles.metricAxis} aria-hidden="true">
        <span>{start}</span>
        <div
          className={styles.metricBar}
          style={{ inlineSize: `${String(100 / scale)}%` }}
        >
          {children}
        </div>
        <span>{end}</span>
      </div>
    </div>
  );
}

function SpendMetric({
  budget: { used, cap },
  share,
  scale,
  today,
}: {
  budget: NonNullable<GoalStatusBandProps["goal"]["budget"]>;
  share: number;
  scale: number;
  today?: number;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const over = used !== null && used > cap;
  const limit = formats.money(cap, currencyOptions);
  const amount = used === null ? null : formats.money(used, currencyOptions);
  const excess = over ? formats.money(used - cap, currencyOptions) : "";
  const value =
    amount === null
      ? t("ui.goals.goalStatus.spendNothingReported", { limit })
      : t("ui.goals.goalStatus.spendValue", {
          over: over ? "yes" : "no",
          amount,
          limit,
          excess,
        });
  const spendState = over
    ? "over"
    : today === undefined
      ? "plain"
      : pace(ratio(used ?? 0, cap), today);
  const name =
    amount === null
      ? t("ui.goals.goalStatus.spendNothingReportedName", { limit })
      : t("ui.goals.goalStatus.spendName", {
          amount,
          limit,
          excess,
          state: spendState,
        });

  return (
    <Metric
      name={name}
      label={t("ui.goals.goalStatus.spendLabel")}
      value={value}
      start={formats.money(0, { maximumFractionDigits: 0 })}
      end={limit}
      scale={scale}
    >
      <div className={styles.spendTrack}>
        {share > 0 && (
          <span
            className={styles.spendFill}
            style={{ inlineSize: `${String(Math.min(share, 100))}%` }}
          />
        )}
        {over && (
          <>
            <span
              className={styles.spendOverflow}
              style={{
                inlineSize: `max(var(--space-3xs), calc(${String(share - 100)}% - var(--space-3xs)))`,
              }}
            />
            <span className={styles.spendCap} />
          </>
        )}
        <TodayTick
          today={today}
          over={today !== undefined && share > today * 100}
        />
      </div>
    </Metric>
  );
}

export function GoalStatusBand({
  goal,
  today,
  className,
  render,
  ...props
}: GoalStatusBandProps) {
  const t = useTranslations();
  const formats = useFormats();
  const { budget, checks, due } = goal;
  const tick = spendToday(checks, today?.fraction);
  const over = budget?.used != null && budget.used > budget.cap;
  const share =
    budget && budget.cap > 0
      ? Math.round(((budget.used ?? 0) / budget.cap) * 100)
      : over
        ? 120
        : 0;
  const scale = over ? Math.max(1.2, share / 100) : 1;
  const detail = goal.reason ?? goal.note;
  const checksValue =
    checks.kind === "proposed"
      ? t("ui.goals.goalStatus.proposedShort", {
          number: checks.total,
          count: formats.number(checks.total),
        })
      : t("ui.goals.goalStatus.tally", {
          passed: formats.number(checks.passed),
          total: formats.number(checks.total),
        });

  const own = {
    className: partClassName(styles.band, className),
    "data-variant": "band",
    role: "group",
    "aria-label": t("ui.goals.goalStatus.bandLabel", { name: goal.name }),
    children: (
      <>
        <div className={styles.bandHeading}>
          <span className={styles.bandName} dir="auto">
            {goal.name}
          </span>
          <span className={styles.bandKey}>{goal.key}</span>
          <InlineOverflow as="span" className={styles.bandMeta}>
            <Metadata goal={goal} />
          </InlineOverflow>
          {goal.copy && <Tag>{t("ui.goals.goalStatus.demoCopy")}</Tag>}
        </div>
        <div className={styles.bandState}>
          <GoalState state={goal.state} />
          {detail && <span>{detail}</span>}
        </div>
        {goal.update && (
          <p className={styles.bandUpdate}>
            <GoalUpdate update={goal.update} />
          </p>
        )}
        <div className={styles.metrics}>
          <Metric
            name={checksName(t, formats, checks, true)}
            label={t("ui.goals.goalStatus.checksLabel")}
            value={checksValue}
            scale={1}
          >
            <CheckPipsTrack
              className={styles.pips}
              states={checkStates(checks, goal.state === "dropped")}
            />
          </Metric>
          {budget ? (
            <SpendMetric
              budget={budget}
              share={share}
              today={tick}
              scale={scale}
            />
          ) : (
            <p className={styles.noBudget}>
              {t("ui.goals.goalStatus.noBudget")}
            </p>
          )}
        </div>
        {budget && today && tick !== undefined && (
          <p className={styles.tickLegend}>
            <span aria-hidden="true" />
            {t("ui.goals.goalStatus.tickLegend", {
              date: today.date,
              percent: formats.percent(tick),
              due,
            })}
          </p>
        )}
      </>
    ),
  };
  return renderElement("div", mergeProps(own, props), render);
}

export type GoalStatusWordsProps = Omit<PartProps<"div">, "children"> & {
  goal: GoalStatusData;
  detail?: ReactNode;
};

function PlainDetail({ goal }: { goal: GoalStatusData }) {
  const t = useTranslations();
  const formats = useFormats();
  const { checks } = goal;
  const passed = formats.number(checks.passed);
  const total = formats.number(checks.total);
  const count = (chunks: ReactNode) => (
    <span className={styles.wordCount}>
      <bdi>{chunks}</bdi>
    </span>
  );
  if (checks.kind === "recurring")
    return (
      <>
        {t.rich("ui.goals.goalStatus.plainRecurring", {
          passed,
          total,
          totalNumber: checks.total,
          count,
        })}
      </>
    );
  if (goal.state === "dropped")
    return (
      <>
        {t.rich("ui.goals.goalStatus.plainDropped", { passed, total, count })}
      </>
    );
  return (
    <>
      {t.rich("ui.goals.goalStatus.plainDefault", {
        hasLate: goal.late ? "yes" : "no",
        late: goal.late ?? "",
        due: goal.due,
        passed,
        total,
        count,
      })}
    </>
  );
}

export function GoalStatusWords({
  goal,
  detail,
  className,
  render,
  ...props
}: GoalStatusWordsProps) {
  const t = useTranslations();
  const state = resolveStatusLabel(t, { object: "goal", state: goal.state });
  const own = {
    className: partClassName(styles.words, className),
    "data-variant": "words",
    children: (
      <>
        <span className={styles.rowName}>{goal.name}</span>
        <span className={styles.wordsLine}>
          <strong>{state?.label}</strong> ·{" "}
          {detail ?? <PlainDetail goal={goal} />}
          {goal.reason && (
            <>
              {" · "}
              <bdi>{goal.reason}</bdi>
            </>
          )}
        </span>
        {goal.copy && goal.space && (
          <span className={styles.wordsLine}>
            {t.rich("ui.goals.goalStatus.demoCopySpace", {
              space: goal.space,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        )}
      </>
    ),
  };
  return renderElement("div", mergeProps(own, props), render);
}

const rollupStates = [
  { id: "off", tone: "danger" },
  { id: "risk", tone: "warning" },
  { id: "on", tone: "success" },
] as const;

type RollupState = (typeof rollupStates)[number]["id"];

function rollupWords(
  t: Translate,
  id: RollupState,
  number: number,
  countText: string,
) {
  const b = (chunks: ReactNode) => <b className={styles.wordCount}>{chunks}</b>;
  switch (id) {
    case "off":
      return t.rich("ui.goals.goalStatus.rollupOff", {
        number,
        count: countText,
        b,
      });
    case "risk":
      return t.rich("ui.goals.goalStatus.rollupRisk", {
        number,
        count: countText,
        b,
      });
    case "on":
      return t.rich("ui.goals.goalStatus.rollupOn", {
        number,
        count: countText,
        b,
      });
  }
}

export type GoalStatusRollupItem = {
  name: string;
  counts: Partial<Record<RollupState, number>>;
  summary?: boolean;
};

export type GoalStatusRollupProps = Omit<PartProps<"div">, "children"> & {
  items: readonly GoalStatusRollupItem[];
};

export function GoalStatusRollup({
  items,
  className,
  render,
  ...props
}: GoalStatusRollupProps) {
  const t = useTranslations();
  const formats = useFormats();
  const labels: Record<RollupState, string> = {
    off: t("ui.goals.goalStatus.rollupOffLabel"),
    risk: t("ui.goals.goalStatus.rollupRiskLabel"),
    on: t("ui.goals.goalStatus.rollupOnLabel"),
  };
  const own = {
    className: partClassName(styles.rollup, className),
    "data-variant": "rollup",
    children: items.map(({ name, counts, summary }) => {
      const parts = rollupStates
        .map((state) => ({
          ...state,
          label: labels[state.id],
          count: counts[state.id] ?? 0,
        }))
        .filter(({ count }) => count > 0);
      return (
        <div
          className={styles.rollupRow}
          data-summary={summary || undefined}
          key={name}
        >
          <span className={styles.rollupName}>{name}</span>
          {parts.length > 0 ? (
            <StackedBar
              className={styles.rollupBar}
              name={t("ui.goals.goalStatus.rollupBarName", { name })}
              parts={parts}
              size="thin"
              variant="state"
              cells={false}
              legend={false}
            />
          ) : (
            <span className={styles.rollupEmpty} aria-hidden="true" />
          )}
          <span className={styles.wordsLine} dir="auto">
            {parts.length > 0
              ? parts.map(({ id, count }, index) => (
                  <Fragment key={id}>
                    {index > 0 && " · "}
                    {rollupWords(t, id, count, formats.number(count))}
                  </Fragment>
                ))
              : t("ui.goals.goalStatus.rollupEmpty")}
          </span>
        </div>
      );
    }),
  };
  return renderElement("div", mergeProps(own, props), render);
}
