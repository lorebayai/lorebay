"use client";

import { useFormats } from "../../../format";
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

import { cumulativeSpendLabel } from "./cumulative-label";

export { cumulativeSpendLabel };

function reportingExplanation(
  t: Translate,
  { name, vendor, harness }: SpendFigureAgent,
  report: SpendReport,
) {
  const tool = vendor || harness;
  const agent = `\u2068${name}\u2069`;
  if (report.kind === "stopped") {
    return t("ui.agentWidgets.spendFigure.lastReportedOn", {
      agent,
      date: report.lastReported,
    });
  }
  if (report.kind === "subscription") {
    return t("ui.agentWidgets.spendFigure.noDailySpend", {
      agent,
      tool: tool ? "named" : "none",
      vendor: `\u2068${tool ?? ""}\u2069`,
    });
  }
  if (report.basis === "estimated") {
    return t("ui.agentWidgets.spendFigure.estimated", {
      agent,
      tool: tool
        ? `\u2068${tool}\u2069`
        : t("ui.agentWidgets.spendFigure.itsTool"),
    });
  }
  return t("ui.agentWidgets.spendFigure.metered", {
    agent,
    tool: tool
      ? `\u2068${tool}\u2069`
      : t("ui.agentWidgets.spendFigure.itsTool"),
  });
}

function AgentActionLabel({
  intent,
  name,
}: {
  intent: "stop" | "open";
  name: string;
}) {
  const t = useTranslations();
  const label = name.trimEnd();
  const lastWord = label.search(/\S+$/u);
  return t.rich("ui.agentWidgets.spendFigure.agentAction", {
    action: intent,
    first: label.slice(0, lastWord),
    last: label.slice(lastWord),
    name: (chunks) => <bdi>{chunks}</bdi>,
    end: (chunks) => (
      <span className={styles.actionEnd}>
        {chunks}
        <Icon className={styles.chevron} icon={ChevronRight} />
      </span>
    ),
  });
}

function SpendInfo({
  agent,
  report,
  onHowToStop,
}: Pick<SpendFigureProps, "agent" | "report" | "onHowToStop">) {
  const t = useTranslations();
  return (
    <Popover presentation="popover">
      <PopoverTrigger
        render={
          <IconButton
            icon={Info}
            label={t("ui.agentWidgets.spendFigure.reportInfo", {
              name: `\u2068${agent.name}\u2069`,
            })}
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
          {t("ui.agentWidgets.spendFigure.reportedByAgents")}
        </PopoverTitle>
        <PopoverDescription>
          {reportingExplanation(t, agent, report)}
        </PopoverDescription>
        <p>{t("ui.agentWidgets.spendFigure.eachAgentsOwnToolEnforces")}</p>
        {onHowToStop && (
          <PopoverClose className={styles.action} onClick={onHowToStop}>
            <AgentActionLabel intent="stop" name={agent.name} />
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
  const t = useTranslations();
  return (
    <p className={styles.stopped}>
      <span className={styles.stoppedAge}>
        <Icon className={styles.clock} icon={Clock} />
        <span>{t("ui.agentWidgets.spendFigure.stopped", { age })}</span>
      </span>
      {href && (
        <>
          <span aria-hidden="true">·</span>
          <Link href={href} className={styles.openAgent}>
            <AgentActionLabel intent="open" name={name} />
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
  const format = useFormats();
  const { name, vendor, harness, letter, tone, provenance } = agent;
  const harnessName = harness ?? vendor;
  const stat = variant === "stat";
  const amount = report.kind === "reported" ? format.money(report.amount) : "";
  const cumulative =
    report.kind === "reported" && report.amountPeriod === "cumulative";
  const bars =
    report.kind === "reported" && days?.length ? (
      <BarSeries
        name={t("ui.agentWidgets.spendFigure.chart", {
          name: `\u2068${name}\u2069`,
          count: days.length,
        })}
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
        name={t("ui.agentWidgets.spendFigure.statName", {
          period: cumulative ? "total" : "today",
          name: `\u2068${name}\u2069`,
        })}
        value={amount}
        label={t("ui.agentWidgets.spendFigure.statAge", {
          period: cumulative ? "total" : "today",
          total: cumulativeSpendLabel(t),
          age: report.age,
        })}
      />
    ) : report.kind === "subscription" ? (
      <p className={styles.dailySpendUnavailableStat}>
        {t("ui.agentWidgets.spendFigure.dailySpendUnavailable")}
      </p>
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
                  ? t("ui.agentWidgets.spendFigure.lastReported", {
                      date: report.lastReported,
                    })
                  : t("ui.agentWidgets.spendFigure.reportedBy", {
                      name: `\u2068${name}\u2069`,
                    })}
              </span>
              {onHowToStop && (
                <>
                  <span aria-hidden="true">·</span>
                  <button
                    type="button"
                    className={styles.action}
                    onClick={onHowToStop}
                  >
                    <AgentActionLabel intent="stop" name={name} />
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
                      {t("ui.agentWidgets.spendFigure.rowAge", {
                        period: cumulative ? "total" : "today",
                        total: cumulativeSpendLabel(t),
                        age: report.age,
                      })}
                    </small>
                  </p>
                )}
                {report.kind === "subscription" && (
                  <p className={styles.dailySpendUnavailable}>
                    {t("ui.agentWidgets.spendFigure.dailySpendUnavailable")}
                  </p>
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
