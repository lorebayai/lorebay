"use client";

import { useTranslations } from "#translator";
import type { PartProps } from "@ui-sdk/react/primitive";
import { History } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import { FoldRow } from "../../../patterns/fold-row";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import {
  TaskStrip,
  TaskStripList,
  type TaskStripTask,
} from "../../tasks/task-strip";
import styles from "./span-strip.module.css";

export type SpanStripSpend = {
  amount: number | null;
  unit?: string;
  soFar?: boolean;
};

type PeriodDetails = {
  id: string;
  range: string;
  headline: string;
  checks: { passed: number; total: number };
  spend: SpanStripSpend;
};

export type SpanStripEndedPeriod = PeriodDetails & {
  live?: false;
  tasksEnded: number;
  failed?: number;
};

export type SpanStripLivePeriod = PeriodDetails & {
  live: true;
  tasks: readonly TaskStripTask[];
};

export type SpanStripPeriod = SpanStripEndedPeriod | SpanStripLivePeriod;

export type SpanStripProps = Omit<
  PartProps<"section">,
  "children" | "title"
> & {
  title: string;
  goalName: string;
  /** Periods in chronological order, with the live period last when present. */
  periods: readonly SpanStripPeriod[];
  variant?: "dated" | "live" | "phone";
  /** Number of earlier dated periods to display as condensed cells. */
  compactCount?: number;
  firstDate?: string;
  summary?: string;
  defaultTasksOpen?: boolean;
};

function failedCount(period: SpanStripPeriod) {
  return period.live
    ? period.tasks.filter(({ state }) => state === "failed").length
    : (period.failed ?? 0);
}

function Failure({ children }: { children: string }) {
  return (
    <span className={styles.failure}>
      <span className={styles.failureMark} aria-hidden="true" />
      {children}
    </span>
  );
}

function LiveTasks({
  tasks,
  defaultOpen,
}: {
  tasks: readonly TaskStripTask[];
  defaultOpen: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  return (
    <FoldRow
      className={styles.fold}
      defaultOpen={defaultOpen}
      label={t("ui.goalCards.spanStrip.liveTasks", {
        number: tasks.length,
        count: formats.number(tasks.length),
      })}
    >
      <TaskStripList>
        {tasks.map((task) => (
          <TaskStrip task={task} key={task.taskKey} />
        ))}
      </TaskStripList>
    </FoldRow>
  );
}

function ChecksBar({ checks: { passed, total } }: SpanStripPeriod) {
  const fraction = total > 0 ? Math.min(1, Math.max(0, passed / total)) : 0;
  const style = { "--span-strip-passed": fraction } as CSSProperties;

  return (
    <div className={styles.checksBar} aria-hidden="true" style={style}>
      <span className={styles.passed} />
    </div>
  );
}

function Spend({ value }: { value: SpanStripSpend }) {
  const t = useTranslations();
  const formats = useFormats();
  if (value.amount === null) {
    return <>{t("ui.goalCards.spanStrip.spendNothingReported")}</>;
  }
  const mono = (chunks: ReactNode) => (
    <span className={styles.mono}>{chunks}</span>
  );
  const unit = value.unit?.trim();
  if (unit && unit.toLowerCase() !== "usd") {
    const amount = formats.number(value.amount, {
      maximumSignificantDigits: 15,
    });
    const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
    return (
      <>
        {t.rich(
          value.soFar
            ? "ui.goalCards.spanStrip.spendUnitSoFar"
            : "ui.goalCards.spanStrip.spendUnit",
          { amount, unit, mono, v: bdi },
        )}
      </>
    );
  }
  const amount = formats.money(value.amount, {
    maximumFractionDigits: 2,
    minimumFractionDigits: 0,
  });
  if (!value.soFar) return <span className={styles.mono}>{amount}</span>;
  return <>{t.rich("ui.goalCards.spanStrip.spendSoFar", { amount, mono })}</>;
}

function PeriodCell({
  period,
  compact,
  defaultTasksOpen,
}: {
  period: SpanStripPeriod;
  compact: boolean;
  defaultTasksOpen: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const failed = failedCount(period);
  const liveTasks = period.live
    ? period.tasks.filter(({ state }) => state !== "failed")
    : undefined;
  const failure = failed > 0 && (
    <Failure>
      {t("ui.goalCards.spanStrip.failedCount", {
        number: failed,
        count: formats.number(failed),
      })}
    </Failure>
  );

  return (
    <li
      className={styles.cell}
      data-state={period.live ? "live" : failed > 0 ? "failed" : "ended"}
      data-size={compact ? "compact" : "full"}
    >
      <span className={styles.dates}>{period.range}</span>
      {compact ? (
        <VisuallyHidden>{period.headline}</VisuallyHidden>
      ) : (
        <p className={styles.headline}>
          {period.live && (
            <small>{t("ui.goalCards.spanStrip.nowPrefix")}</small>
          )}
          {period.headline}
        </p>
      )}
      <ChecksBar {...period} />
      {compact && !period.live ? (
        <p className={styles.tally}>
          {period.tasksEnded > 0 && (
            <span>
              {t.rich("ui.goalCards.spanStrip.endedCompact", {
                number: period.tasksEnded,
                count: formats.number(period.tasksEnded),
                mono: (chunks) => <span className={styles.mono}>{chunks}</span>,
              })}
            </span>
          )}
          {failure}
          <span className={styles.mono}>
            {t.rich("ui.goalCards.spanStrip.checksCompact", {
              passed: formats.number(period.checks.passed),
              total: formats.number(period.checks.total),
              sr: (chunks) => <VisuallyHidden>{chunks}</VisuallyHidden>,
            })}
          </span>
        </p>
      ) : (
        <p className={styles.tally}>
          {(period.live || period.tasksEnded > 0 || failed > 0) && (
            <span>
              {period.live ? (
                <>
                  {failure}
                  {failed > 0 && " · "}
                  {t("ui.goalCards.spanStrip.liveCount", {
                    number: liveTasks?.length ?? 0,
                    count: formats.number(liveTasks?.length ?? 0),
                  })}
                </>
              ) : (
                <>
                  {period.tasksEnded > 0 &&
                    t("ui.goalCards.spanStrip.tasksEnded", {
                      number: period.tasksEnded,
                      count: formats.number(period.tasksEnded),
                    })}
                  {period.tasksEnded > 0 && failed > 0 && " · "}
                  {failure}
                </>
              )}
            </span>
          )}
          <span>
            {t.rich("ui.goalCards.spanStrip.checks", {
              passed: formats.number(period.checks.passed),
              total: formats.number(period.checks.total),
              mono: (chunks) => <span className={styles.mono}>{chunks}</span>,
            })}
            {" · "}
            <Spend value={period.spend} />
          </span>
        </p>
      )}
      {liveTasks && (
        <LiveTasks tasks={liveTasks} defaultOpen={defaultTasksOpen} />
      )}
    </li>
  );
}

function DatedPeriods({
  goalName,
  periods,
  compactCount,
  defaultTasksOpen,
}: {
  goalName: string;
  periods: readonly SpanStripPeriod[];
  compactCount: number;
  defaultTasksOpen: boolean;
}) {
  const t = useTranslations();
  const scroller = useRef<HTMLDivElement>(null);
  const row = useRef<HTMLUListElement>(null);
  const stopInitialScroll = useRef<(() => void) | null>(null);

  useLayoutEffect(() => {
    stopInitialScroll.current?.();
  }, [periods, compactCount]);

  useLayoutEffect(() => {
    const region = scroller.current;
    const list = row.current;
    if (!region || !list) return;

    let active = true;
    let initialOffset = region.scrollLeft;
    const placeAtEnd = () => {
      if (!active) return;
      const direction = getComputedStyle(region).direction === "rtl" ? -1 : 1;
      region.scrollLeft = direction * region.scrollWidth;
      initialOffset = region.scrollLeft;
    };
    const observer = new ResizeObserver(placeAtEnd);
    const settle = () => {
      active = false;
      observer.disconnect();
      for (const event of input) region.removeEventListener(event, settle);
      region.removeEventListener("scroll", onScroll);
      stopInitialScroll.current = null;
    };
    const input = ["pointerdown", "keydown", "wheel", "focusin"];
    const onScroll = () => {
      if (region.scrollLeft !== initialOffset) settle();
    };

    // Font metrics can change the first scroll range, but input belongs to the reader.
    placeAtEnd();
    if (document.fonts.status !== "loading") return;

    observer.observe(region);
    observer.observe(list);
    stopInitialScroll.current = settle;
    for (const event of input) {
      region.addEventListener(event, settle, { passive: true });
    }
    region.addEventListener("scroll", onScroll, { passive: true });
    void document.fonts.ready.then(() => {
      if (!active) return;
      placeAtEnd();
      settle();
    });
    return settle;
  }, []);

  return (
    <div
      aria-label={t("ui.goalCards.spanStrip.periodsLabel", { goalName })}
      className={styles.scroll}
      ref={scroller}
      role="region"
      tabIndex={0}
    >
      <ul className={styles.row} ref={row} role="list">
        {periods.map((period, index) => (
          <PeriodCell
            key={period.id}
            period={period}
            compact={!period.live && index < compactCount}
            defaultTasksOpen={defaultTasksOpen}
          />
        ))}
      </ul>
    </div>
  );
}

function LiveSummary({
  goalName,
  periods,
  firstDate,
  summary,
  defaultTasksOpen,
}: {
  goalName: string;
  periods: readonly SpanStripPeriod[];
  firstDate?: string;
  summary?: string;
  defaultTasksOpen: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const last = periods.at(-1);
  const live = last?.live ? last : undefined;
  const failed = periods.filter(
    (period) => !period.live && failedCount(period),
  );

  return (
    <>
      <div className={styles.summaryHead}>
        <h3>{goalName}</h3>
        {summary && <span>{summary}</span>}
      </div>
      <ul
        className={styles.marks}
        aria-label={t("ui.goalCards.spanStrip.marksLabel", {
          periodNumber: periods.length,
          periodCount: formats.number(periods.length),
          failedNumber: failed.length,
          failedCount: formats.number(failed.length),
          live: live ? "yes" : "no",
        })}
        role="list"
      >
        {periods.map((period) => {
          const count = failedCount(period);

          return (
            <li
              key={period.id}
              className={styles.mark}
              data-state={period.live ? "live" : count > 0 ? "failed" : "ended"}
              title={period.range}
            >
              <VisuallyHidden>
                {period.live
                  ? t("ui.goalCards.spanStrip.markLive", {
                      range: period.range,
                      passed: formats.number(period.checks.passed),
                      total: formats.number(period.checks.total),
                    })
                  : t("ui.goalCards.spanStrip.markEnded", {
                      range: period.range,
                      taskNumber: period.tasksEnded,
                      taskCount: formats.number(period.tasksEnded),
                      hasFailed: count > 0 ? "yes" : "no",
                      failedNumber: count,
                      failedCount: formats.number(count),
                      passed: formats.number(period.checks.passed),
                      total: formats.number(period.checks.total),
                    })}
              </VisuallyHidden>
            </li>
          );
        })}
      </ul>
      <p className={styles.ends}>
        <span>{firstDate ?? periods[0]?.range}</span>
        {live && (
          <span>
            {t.rich("ui.goalCards.spanStrip.nowHeadline", {
              headline: live.headline,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        )}
      </p>
      {failed.length > 0 && (
        <p className={styles.failedPeriods}>
          <Failure>
            {failed
              .map((period) =>
                t("ui.goalCards.spanStrip.failedPeriod", {
                  range: period.range,
                  number: failedCount(period),
                  count: formats.number(failedCount(period)),
                }),
              )
              .join(" · ")}
          </Failure>
        </p>
      )}
      {live && (
        <LiveTasks
          tasks={live.tasks.filter(({ state }) => state !== "failed")}
          defaultOpen={defaultTasksOpen}
        />
      )}
    </>
  );
}

export function SpanStrip({
  title,
  goalName,
  periods,
  variant = "dated",
  compactCount = 0,
  firstDate,
  summary,
  defaultTasksOpen = true,
  className,
  render,
  ...props
}: SpanStripProps) {
  return (
    <Tray
      {...props}
      className={partClassName(styles.root, className)}
      data-variant={variant}
      render={render}
    >
      <TrayHeader icon={History} heading={<h2>{title}</h2>} />
      <Card
        className={styles.sheet}
        size={variant === "phone" ? "tight" : "default"}
      >
        {variant === "dated" && (
          <DatedPeriods
            goalName={goalName}
            periods={periods}
            compactCount={compactCount}
            defaultTasksOpen={defaultTasksOpen}
          />
        )}
        {variant === "live" && (
          <LiveSummary
            goalName={goalName}
            periods={periods}
            firstDate={firstDate}
            summary={summary}
            defaultTasksOpen={defaultTasksOpen}
          />
        )}
        {variant === "phone" && (
          <ul className={styles.list} role="list">
            {[...periods].reverse().map((period) => (
              <PeriodCell
                key={period.id}
                period={period}
                compact={false}
                defaultTasksOpen={defaultTasksOpen}
              />
            ))}
          </ul>
        )}
      </Card>
    </Tray>
  );
}
