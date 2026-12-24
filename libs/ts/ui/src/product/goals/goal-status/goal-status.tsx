import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Clock } from "lucide-react";
import { Fragment, type ReactNode } from "react";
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

function pace(fraction: number, today: number) {
  if (Math.abs(fraction - today) <= 0.1) return "level with today";
  return fraction > today ? "ahead of today" : "behind today";
}

function checksName({
  passed,
  says = 0,
  failed,
  total,
  kind,
}: GoalStatusChecks) {
  if (kind === "proposed")
    return `${String(total)} checks proposed, none run yet`;
  if (kind === "recurring")
    return `Held ${String(passed)} of ${String(total)} weeks`;
  const claimed = says > 0 ? `, ${String(says)} more the agent says pass` : "";
  const failures = failed > 0 ? `, ${String(failed)} failed` : "";
  return `Checks ${String(passed)} of ${String(total)}${claimed}${failures}`;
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
  return (
    <div className={styles.progress} role="img" aria-label={checksName(checks)}>
      <CheckPipsTrack
        className={styles.pips}
        states={checkStates(checks, frozen)}
      />
      <span className={styles.fraction} aria-hidden="true" dir="auto">
        {checks.kind === "proposed"
          ? `${String(checks.total)} checks`
          : `${String(checks.passed)} of ${String(checks.total)}`}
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
  return (
    <>
      {goal.space && `${goal.space} · `}
      {showLate && goal.late ? (
        <strong className={styles.late}>{goal.late}</strong>
      ) : (
        <span className={styles.due}>due {goal.due}</span>
      )}
      {goal.waitingOnYou && " · Waiting on you"}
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
                <small>
                  {goal.copy && "Demo copy · "}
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
              </InlineOverflow>
              <GoalState state={goal.state} className={styles.rowState} />
              <GoalStatusProgress
                checks={goal.checks}
                frozen={goal.state === "dropped"}
              />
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

const dollars = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 2,
  minimumFractionDigits: 0,
});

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
  const over = used !== null && used > cap;
  const limit = dollars.format(cap);
  const amount = used === null ? null : dollars.format(used);
  const excess = over ? dollars.format(used - cap) : "";
  const value =
    amount === null
      ? `nothing reported · ${limit} budget`
      : `${amount} of ${limit}${over ? ` · ${excess} over` : ""}`;
  const name =
    amount === null
      ? `Spend nothing reported of ${limit}.`
      : `Spend ${amount} of ${limit}${over ? `, ${excess} over budget` : today === undefined ? "" : `, ${pace(ratio(used ?? 0, cap), today)}`}.`;

  return (
    <Metric
      name={name}
      label="Spend"
      value={value}
      start="$0"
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
      ? `${String(checks.total)} proposed`
      : `${String(checks.passed)} of ${String(checks.total)}`;

  const own = {
    className: partClassName(styles.band, className),
    "data-variant": "band",
    role: "group",
    "aria-label": `${goal.name} status`,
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
          {goal.copy && <Tag>Demo copy</Tag>}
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
            name={`${checksName(checks)}.`}
            label="Checks"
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
              No budget set. Spend is not tracked for this goal.
            </p>
          )}
        </div>
        {budget && today && tick !== undefined && (
          <p className={styles.tickLegend}>
            <span aria-hidden="true" />
            Today, {today.date}: {Math.round(tick * 100)}% of the time to {due}{" "}
            is gone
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
  const { checks } = goal;
  const count = (
    <span className={styles.wordCount}>
      <bdi>
        {checks.passed} of {checks.total}
      </bdi>
    </span>
  );
  if (checks.kind === "recurring") return <>held {count} weeks</>;
  if (goal.state === "dropped") return <>{count} checked when it stopped</>;
  return (
    <>
      {goal.late ?? `due ${goal.due}`} · {count} checked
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
          {goal.reason && ` · ${goal.reason}`}
        </span>
        {goal.copy && goal.space && (
          <span className={styles.wordsLine}>Demo copy · {goal.space}</span>
        )}
      </>
    ),
  };
  return renderElement("div", mergeProps(own, props), render);
}

const rollupStates = [
  { id: "off", label: "off track", tone: "danger" },
  { id: "risk", label: "at risk", tone: "warning" },
  { id: "on", label: "on track", tone: "success" },
] as const;

type RollupState = (typeof rollupStates)[number]["id"];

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
  const own = {
    className: partClassName(styles.rollup, className),
    "data-variant": "rollup",
    children: items.map(({ name, counts, summary }) => {
      const parts = rollupStates
        .map((state) => ({
          ...state,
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
              name={`${name} goals by status`}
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
              ? parts.map(({ id, label, count }, index) => (
                  <Fragment key={id}>
                    {index > 0 && " · "}
                    <b className={styles.wordCount}>{count}</b> {label}
                  </Fragment>
                ))
              : "No goals yet"}
          </span>
        </div>
      );
    }),
  };
  return renderElement("div", mergeProps(own, props), render);
}
