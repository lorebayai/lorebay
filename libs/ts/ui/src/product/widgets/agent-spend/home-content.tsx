import { useTranslations } from "#translator";
import { Figure } from "@lorebay/ui/figure";
import { useFormats } from "@lorebay/ui/format";

import {
  Agent,
  Count,
  Empty,
  Rows,
  inScope,
  sizeLimit,
  type WidgetContentProps,
} from "@lorebay/ui/widget-content";
import { cumulativeSpendLabel } from "../../agents/spend-figure/cumulative-label";
import css from "../widget-content/widget-content.module.css";
import {
  GoalBudgets,
  SpendHistory,
  SpendIntervalCaption,
  compareReports,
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
export function spendHomeRows(
  rows: readonly HomeSpendReading[],
  {
    scope,
    filters,
    readOnly,
  }: Pick<WidgetContentProps, "scope" | "filters" | "readOnly">,
) {
  return rows.filter(
    (row) =>
      inScope(scope, row.space) &&
      !readOnly &&
      row.visible &&
      (!filters?.vendor || row.vendor === filters.vendor) &&
      (!filters?.goal || row.goalNames?.includes(filters.goal)),
  );
}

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
  const t = useTranslations();
  const format = useFormats();
  const records = spendHomeRows(data.spend, { scope, filters, readOnly }).sort(
    (a, b) =>
      (order === "largest"
        ? compareReports(a.record, b.record, "largest-figure")
        : 0) ||
      compareReports(a.record, b.record, "latest-report") ||
      format.compare(a.name, b.name),
  );
  if (!records.length)
    return (
      <Empty
        name={t("ui.agentWidgets.agentSpend.title")}
        message={t("ui.agentWidgets.agentSpend.homeEmpty")}
      />
    );
  const reported = records.flatMap(({ record }) => record ?? []);
  const history = spendHistory(data.spendDays ?? [], reported, t, format);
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
  const subscriptionText =
    subscriptions > 0
      ? t("ui.agentWidgets.agentSpend.onSubscription", { count: subscriptions })
      : "";
  const missingText =
    missing > 0
      ? t("ui.agentWidgets.agentSpend.notReporting", { count: missing })
      : "";
  const count =
    subscriptionText && missingText
      ? t("ui.agentWidgets.agentSpend.summaryBoth", {
          subscriptions: subscriptionText,
          stopped: missingText,
        })
      : subscriptionText || missingText;
  const agentSpendHref = ({ id, record }: HomeSpendReading) =>
    `${contributors[id]?.href ?? record?.agentHref ?? `/agents/${id}`}#spend`;
  const [first] = records;
  return (
    <>
      <Figure name={t("ui.agentWidgets.agentSpend.homeFigureName")}>
        <div className={css.countLine}>
          <Count
            value={format.money(history.todayTotal)}
            label={t("ui.agentWidgets.agentSpend.reportedToday")}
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
            .map((reading) => {
              const { name, id, record } = reading;
              const report = record?.report;
              const basis =
                report?.kind === "reported"
                  ? t(
                      report.basis === "estimated"
                        ? "ui.agentWidgets.agentSpend.estimated"
                        : "ui.agentWidgets.agentSpend.metered",
                    )
                  : "";
              return {
                id,
                title: <Agent name={name} contributors={contributors} />,
                note:
                  report?.kind === "reported"
                    ? report.amountPeriod === "cumulative"
                      ? t("ui.agentWidgets.agentSpend.reportedCumulativeNote", {
                          period: cumulativeSpendLabel(t),
                          basis,
                          age: report.age,
                        })
                      : t("ui.agentWidgets.agentSpend.reportedNote", {
                          basis,
                          age: report.age,
                        })
                    : report?.kind === "stopped"
                      ? t("ui.agentWidgets.agentSpend.stoppedNote", {
                          age: report.age,
                        })
                      : undefined,
                mark:
                  report?.kind === "reported"
                    ? format.money(report.amount)
                    : report?.kind === "subscription"
                      ? t("ui.agentWidgets.agentSpend.subscription")
                      : t("ui.agentWidgets.agentSpend.noReport"),
                open: offline
                  ? undefined
                  : () => {
                      onOpen(
                        name,
                        t("ui.agentWidgets.agentSpend.spendReportedByAgent"),
                        agentSpendHref(reading),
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
          {t("ui.agentWidgets.agentSpend.reportedByAgents")}
          {!offline && first && (
            <>
              {" · "}
              <a
                href={agentSpendHref(first)}
                onClick={(event) => {
                  if (
                    event.defaultPrevented ||
                    event.button !== 0 ||
                    event.altKey ||
                    event.ctrlKey ||
                    event.metaKey ||
                    event.shiftKey
                  )
                    return;
                  event.preventDefault();
                  onOpen(first.name, undefined, agentSpendHref(first));
                }}
              >
                {t.rich("ui.agentWidgets.agentSpend.howToStopHome", {
                  single: records.length === 1 ? "yes" : "no",
                  name: first.name,
                  v: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </a>
            </>
          )}
        </p>
      )}
    </>
  );
}
