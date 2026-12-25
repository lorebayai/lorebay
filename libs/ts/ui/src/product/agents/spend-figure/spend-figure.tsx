"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronRight, Clock, Info } from "lucide-react";
import { Icon } from "../../../icon";
import { BarSeries, type BarSeriesPoint } from "../../../patterns/bar-series";
import { StatFigure } from "../../../patterns/stat-figure";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "../../../primitives/popover";
import { partClassName } from "../../../styles/part-class-name";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { HarnessLogo } from "../harness-logo";
import styles from "./spend-figure.module.css";

export type SpendFigureAgent = Pick<
  AgentMarkProps,
  "name" | "letter" | "tone" | "harness" | "provenance"
> & {
  /** The tool's display name for the reporting explanation. */
  vendor?: string;
};

export type SpendReport =
  | {
      kind: "reported";
      amount: number;
      /** A total through the report time, including earlier days. */
      amountPeriod?: "cumulative";
      age: string;
      basis?: "metered" | "estimated";
    }
  | { kind: "subscription" }
  | { kind: "stopped"; lastReported: string; age: string };

export type SpendFigureProps = Omit<PartProps<"div">, "children"> & {
  agent: SpendFigureAgent;
  report: SpendReport;
  variant?: "row" | "stat";
  /** Daily USD amounts, oldest first, with the current day last. */
  days?: readonly BarSeriesPoint[];
  showInfo?: boolean;
  agentHref?: string;
  onHowToStop?: () => void;
};

const money = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});
const subscriptionLabel = "On a subscription";
export function cumulativeSpendLabel(t: Translate) {
  return t("ui.agents.spend.totalToDate");
}

function reportingExplanation(
  { name, vendor, harness }: SpendFigureAgent,
  report: SpendReport,
) {
  const tool = vendor || harness;
  if (report.kind === "stopped") {
    return `${name} last reported on ${report.lastReported}.`;
  }
  if (report.kind === "subscription") {
    const subscription = tool
      ? `${/^[aeiou]/i.test(tool) ? "an" : "a"} ${tool}`
      : "a";
    return `${name} runs on ${subscription} subscription, so it reports no spend per day.`;
  }
  if (report.basis === "estimated") {
    return `${name} estimates this from its own runs at ${tool || "its tool"}.`;
  }
  return `${name} reports what ${tool || "its tool"} meters for it.`;
}

function AgentActionLabel({ action, name }: { action: string; name: string }) {
  const label = name.trimEnd();
  const lastWord = label.search(/\S+$/u);
  return (
    <>
      {action} {label.slice(0, lastWord)}
      <span className={styles.actionEnd}>
        {label.slice(lastWord)}
        <Icon className={styles.chevron} icon={ChevronRight} />
      </span>
    </>
  );
}

function SpendInfo({
  agent,
  report,
  onHowToStop,
}: Pick<SpendFigureProps, "agent" | "report" | "onHowToStop">) {
  return (
    <Popover presentation="popover">
      <PopoverTrigger
        render={
          <IconButton
            icon={Info}
            label={`How ${agent.name}'s spend is reported`}
            size="sm"
            className={styles.trigger}
          />
        }
      />
      <PopoverContent
        align="end"
        sideOffset={6}
        initialFocus="content"
        className={styles.popover}
      >
        <PopoverTitle className={styles.popoverTitle}>
          Reported by agents
        </PopoverTitle>
        <PopoverDescription>
          {reportingExplanation(agent, report)}
        </PopoverDescription>
        <p>Each agent&apos;s own tool enforces its limits.</p>
        {onHowToStop && (
          <PopoverClose className={styles.action} onClick={onHowToStop}>
            <AgentActionLabel action="How to stop" name={agent.name} />
          </PopoverClose>
        )}
      </PopoverContent>
    </Popover>
  );
}

function ReportsStopped({
  name,
  age,
  href,
}: {
  name: string;
  age: string;
  href?: string;
}) {
  return (
    <p className={styles.stopped}>
      <span className={styles.stoppedAge}>
        <Icon className={styles.clock} icon={Clock} />
        <span>Reports stopped {age} ago</span>
      </span>
      {href && (
        <>
          <span aria-hidden="true">·</span>
          <Link href={href} className={styles.openAgent}>
            <AgentActionLabel action="Open" name={name} />
          </Link>
        </>
      )}
    </p>
  );
}

export function SpendFigure({
  agent,
  report,
  variant = "row",
  days,
  showInfo = true,
  agentHref,
  onHowToStop,
  className,
  render,
  ...props
}: SpendFigureProps) {
  const t = useTranslations();
  const { name, vendor, harness, letter, tone, provenance } = agent;
  const harnessName = harness ?? vendor;
  const stat = variant === "stat";
  const amount = report.kind === "reported" ? money.format(report.amount) : "";
  const cumulative =
    report.kind === "reported" && report.amountPeriod === "cumulative";
  const bars =
    report.kind === "reported" && days?.length ? (
      <BarSeries
        name={`${name}'s spend per day, last ${String(days.length)} days`}
        points={days.map((point, index) =>
          index === days.length - 1
            ? { ...point, incomplete: point.incomplete ?? true }
            : point,
        )}
        className={stat ? styles.statBars : undefined}
        size={stat ? "widget" : "word"}
      />
    ) : null;
  const info = showInfo && (
    <SpendInfo agent={agent} report={report} onHowToStop={onHowToStop} />
  );

  const statValue =
    report.kind === "reported" ? (
      <StatFigure
        name={`${name}'s spend ${cumulative ? "to date" : "today"}`}
        value={amount}
        label={`${cumulative ? cumulativeSpendLabel(t) : "today"} · ${report.age} ago`}
      />
    ) : report.kind === "subscription" ? (
      <p className={styles.subscriptionStat}>{subscriptionLabel}</p>
    ) : (
      <ReportsStopped name={name} age={report.age} />
    );

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(stat ? styles.stat : styles.row, className),
        "data-variant": variant,
        "data-state": report.kind,
        children: stat ? (
          <>
            <div className={styles.statHeader}>
              {statValue}
              {info}
            </div>
            {bars}
            <p className={styles.footer}>
              <span>
                {report.kind === "stopped"
                  ? `Last reported ${report.lastReported}`
                  : `Reported by ${name}`}
              </span>
              {onHowToStop && (
                <>
                  <span aria-hidden="true">·</span>
                  <button
                    type="button"
                    className={styles.action}
                    onClick={onHowToStop}
                  >
                    <AgentActionLabel action="How to stop" name={name} />
                  </button>
                </>
              )}
            </p>
          </>
        ) : (
          <div className={styles.rowContent}>
            <div className={styles.identity}>
              <div className={styles.byline}>
                <AgentMark
                  className={styles.mark}
                  name={name}
                  letter={letter}
                  tone={tone}
                  muted={report.kind === "stopped"}
                />
                {(harnessName !== undefined || provenance !== undefined) && (
                  <HarnessLogo
                    harness={harnessName}
                    provenance={provenance}
                    namedBy={name}
                    presentation="icon"
                  />
                )}
              </div>
              {report.kind === "stopped" && (
                <ReportsStopped name={name} age={report.age} href={agentHref} />
              )}
            </div>
            {(bars || report.kind !== "stopped" || info) && (
              <div className={styles.end}>
                {bars && <div className={styles.days}>{bars}</div>}
                {report.kind === "reported" && (
                  <p className={styles.value}>
                    <b>{amount}</b>
                    <small>
                      {cumulative && `${cumulativeSpendLabel(t)} · `}
                      {report.age} ago
                    </small>
                  </p>
                )}
                {report.kind === "subscription" && (
                  <p className={styles.subscription}>{subscriptionLabel}</p>
                )}
                {info}
              </div>
            )}
          </div>
        ),
      },
      props,
    ),
    render,
  );
}
