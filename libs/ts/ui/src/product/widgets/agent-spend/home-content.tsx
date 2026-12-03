import { Figure } from "@lorebay/ui/figure";

import {
  Agent,
  Count,
  Empty,
  Rows,
  dollars,
  inScope,
  sizeLimit,
  type WidgetContentProps,
} from "@lorebay/ui/widget-content";
import { cumulativeSpendLabel } from "../../agents/spend-figure/spend-figure";
import css from "../widget-content/widget-content.module.css";
import {
  GoalBudgets,
  SpendHistory,
  SpendIntervalCaption,
  spendHistory,
  type AgentSpendProps,
} from "./agent-spend";
export type HomeSpendReading = {
  id: string;
  name: string;
  space: string;
  record?: AgentSpendProps["records"][number];
  visible: boolean;
  vendor?: string;
  goalNames?: readonly string[];
};
export function HomeAgentSpend({
  size,
  phone,
  preview,
  scope,
  readOnly,
  offline,
  fullList,
  onOpen,
  data,
  contributors,
  order,
  filters,
}: WidgetContentProps & {
  data: {
    spend: readonly HomeSpendReading[];
    spendDays?: AgentSpendProps["days"];
    spendBudgets?: AgentSpendProps["budgets"];
  };
}) {
  const amount = (record: HomeSpendReading) =>
    record.record?.report.kind === "reported" ? record.record.report.amount : 0;
  const reportAge = ({ record }: HomeSpendReading) =>
    record && "reportAgeMinutes" in record ? record.reportAgeMinutes : Infinity;
  const records = data.spend
    .filter(
      (row) =>
        inScope(scope, row.space) &&
        !readOnly &&
        row.visible &&
        (!filters?.vendor || row.vendor === filters.vendor) &&
        (!filters?.goal || row.goalNames?.includes(filters.goal)),
    )
    .sort(
      (a, b) =>
        (order === "largest" ? amount(b) - amount(a) : 0) ||
        reportAge(a) - reportAge(b) ||
        a.name.localeCompare(b.name),
    );
  if (!records.length)
    return (
      <Empty
        name="Agent spend"
        message="Spend will appear here when your agents report it."
      />
    );
  const reported = records.flatMap(({ record }) => record ?? []);
  const history = spendHistory(data.spendDays ?? [], reported);
  const showHistory =
    !phone &&
    (size !== "S" || fullList) &&
    (history.intervals.length > 0 ||
      reported.some(
        ({ report, dailyAmounts }) =>
          report.kind === "reported" ||
          !!Object.keys(dailyAmounts ?? {}).length,
      ));
  const budgets = data.spendBudgets?.filter(
    ({ spaceId, name }) =>
      inScope(scope, spaceId) && (!filters?.goal || filters.goal === name),
  );
  const subscriptions = records.filter(
    ({ record }) => record?.report.kind === "subscription",
  ).length;
  const missing = records.filter(
    ({ record }) => !record || record.report.kind === "stopped",
  ).length;
  const count = [
    subscriptions > 0 && `${String(subscriptions)} on a subscription`,
    missing > 0 && `${String(missing)} not reporting`,
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <>
      <Figure name="Spend reported by agents">
        <div className={css.countLine}>
          <Count
            value={dollars.format(history.todayTotal)}
            label="reported today"
          />
          {count && <p className={css.countComparison}>{count}</p>}
        </div>
      </Figure>
      {showHistory ? (
        <SpendHistory {...history} />
      ) : (
        history.intervals.map(({ key, agent, label }) => (
          <p className={css.caption} key={key}>
            <SpendIntervalCaption agent={agent} label={label} />
          </p>
        ))
      )}
      {!phone && (size !== "S" || preview || fullList) && (
        <Rows
          preview={preview}
          rows={records
            .slice(0, fullList ? undefined : sizeLimit[size])
            .map(({ name, id, record }) => {
              const report = record?.report;
              return {
                id: name,
                title: <Agent name={name} contributors={contributors} />,
                note:
                  report?.kind === "reported"
                    ? [
                        report.amountPeriod === "cumulative" &&
                          cumulativeSpendLabel,
                        report.basis === "estimated" ? "Estimated" : "Metered",
                        `${report.age} ago`,
                      ]
                        .filter(Boolean)
                        .join(" · ")
                    : report?.kind === "stopped"
                      ? `Reports stopped ${report.age} ago`
                      : undefined,
                mark:
                  report?.kind === "reported"
                    ? dollars.format(report.amount)
                    : report?.kind === "subscription"
                      ? "Subscription"
                      : "No report",
                open: offline
                  ? undefined
                  : () => {
                      onOpen(
                        name,
                        "Spend reported by the agent",
                        `/agents/${id}#spend`,
                      );
                    },
              };
            })}
        />
      )}
      {!phone && size === "L" && budgets?.length ? (
        <GoalBudgets budgets={budgets} />
      ) : null}
      {!preview && !readOnly && (
        <p className={css.caption}>
          Reported by agents
          {!offline && records[0] && (
            <>
              {" · "}
              <a href={`/agents/${records[0].id}#spend`}>
                How to stop{" "}
                {records.length === 1 ? records[0].name : "an agent"}
              </a>
            </>
          )}
        </p>
      )}
    </>
  );
}
