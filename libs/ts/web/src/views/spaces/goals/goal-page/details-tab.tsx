"use client";

import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Icon } from "@lorebay/ui/icon";
import { LineChart, type LineChartProps } from "@lorebay/ui/line-chart";
import {
  formatSpendAmount,
  SpendFigure,
  type SpendFigureProps,
} from "@lorebay/ui/spend-figure";
import { formats } from "@lorebay/ui/format";
import { useId, useRef, useState, type ReactNode } from "react";
import {
  GoalGateFields,
  type GoalGateDraft,
} from "../new-goal/goal-setup-view";
import {
  elapsedDays,
  utcDay,
  type StandingOutcome,
  type StandingPeriod,
} from "./goal-model";
import { healthMarks } from "./updates-tab";
import css from "./goal-tabs.module.css";

const periodTones = {
  held: "positive",
  failed: "danger",
  "update-missing": "warning",
} as const;

const periodOutcomeKeys = {
  held: "web.goalPages.details.periodHeld",
  failed: "web.goalPages.details.periodFailed",
  "update-missing": "web.goalPages.details.periodUpdateMissing",
} as const satisfies Record<StandingOutcome, string>;

const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;

interface GoalSpendProps {
  used?: number;
  budget: number;
  currency?: string;
  asOf: string;
  started: string;
  due?: string;
  burnRate?: string;
  samples: LineChartProps["points"];
  budgetUnitReportCount: number;
  reports: readonly SpendFigureProps[];
  onStop?: () => void;
  agent: string;
}

export function GoalSpend({
  used,
  budget,
  currency,
  asOf,
  started,
  due,
  burnRate,
  samples,
  budgetUnitReportCount,
  reports,
  onStop,
  agent,
}: GoalSpendProps) {
  const t = useTranslations();
  const locale = useLocale();
  const format = (amount: number) =>
    formatSpendAmount(t, formats(locale), amount, currency, {
      maximumFractionDigits: 2,
      minimumFractionDigits: 0,
    });
  const utc = formats(locale, "UTC");
  const elapsed = Math.max(1, elapsedDays(started, asOf));
  const daysToLimit =
    budgetUnitReportCount >= 2 && used !== undefined && used > 0
      ? Math.ceil((budget * elapsed) / used)
      : undefined;
  const projected =
    daysToLimit !== undefined
      ? new Date((utcDay(started) + daysToLimit) * 86_400_000).toISOString()
      : undefined;
  const daysBefore = projected && due ? elapsedDays(projected, due) : undefined;
  const term = due ? elapsedDays(started, due) : undefined;
  return (
    <section className={css.spend}>
      <h2 className={css.sectionHeading}>
        {t("web.goalPages.details.agentSpend")}
      </h2>
      <p>
        {used === undefined
          ? t("web.goalPages.details.budgetNothingReported", {
              budget: format(budget),
            })
          : t("web.goalPages.details.spendOfBudget", {
              used: format(used),
              budget: format(budget),
              date: utc.monthDay(asOf),
            })}
      </p>
      {!!samples.length && (
        <LineChart
          name={t("web.goalPages.details.cumulativeSpend")}
          points={samples}
          step
          wash={false}
          formatValue={format}
          max={Math.max(budget, used ?? 0, 1)}
          pace={
            due
              ? { value: budget, label: t("web.goalPages.details.budgetPace") }
              : undefined
          }
          span={
            term && term > 0
              ? (Math.max(1, samples.length - 1) * term) / elapsed
              : undefined
          }
          endDate={due && utc.monthDay(due)}
          references={[
            {
              id: "budget",
              label: t("web.goalPages.details.budget"),
              value: budget,
              tone: "faint",
            },
          ]}
        />
      )}
      {burnRate ? (
        <p>{burnRate}</p>
      ) : (
        projected && (
          <p>
            {t("web.goalPages.details.budgetRunsOut", {
              date: utc.monthDay(projected),
              early: daysBefore !== undefined && daysBefore > 0 ? "yes" : "no",
              days: daysBefore ?? 0,
            })}
          </p>
        )
      )}
      {reports.map((report) => (
        <SpendFigure key={report.agent.name} {...report} />
      ))}
      {used !== undefined && (
        <p>{t("web.goalPages.details.reportedByAgents")}</p>
      )}
      {onStop && (
        <div>
          <Button variant="ghost" size="touch" onClick={onStop}>
            {t.rich("web.goalPages.details.howToStop", { agent, v: bdi })}
          </Button>
        </div>
      )}
    </section>
  );
}

export function GoalPeriodsList({
  periods,
}: {
  periods: readonly StandingPeriod[];
}) {
  const t = useTranslations();
  const locale = useLocale();
  if (!periods.length) return null;
  return (
    <ol className={css.history}>
      {periods
        .slice()
        .reverse()
        .map(({ name, date, outcome }) => (
          <li key={name} className={css.historyRow}>
            <span>
              {name} <small>{formats(locale, "UTC").monthDay(date)}</small>
            </span>
            <span className={css.updateHealth} data-tone={periodTones[outcome]}>
              <Icon icon={healthMarks[periodTones[outcome]]} />
              {t(periodOutcomeKeys[outcome])}
            </span>
          </li>
        ))}
    </ol>
  );
}

export interface DetailsTabProps {
  outcome: ReactNode;
  showHeading?: boolean;
  /** Recorded terms include the outcome in their supplied order. */
  recorded?: boolean;
  addGate?: {
    approvers: readonly string[];
    onAdd: (gate: GoalGateDraft) => void;
  };
  terms: readonly {
    id?:
      | "ask_before"
      | "owner"
      | "key"
      | "done_when"
      | "due"
      | "check_in"
      | "ownership_offer";
    label: string;
    value: ReactNode;
    inferred?: boolean;
    narrow?: boolean;
  }[];
  history?: readonly { id?: string; title: string; detail: ReactNode }[];
  spend?: Omit<GoalSpendProps, "onStop">;
  periods?: readonly StandingPeriod[];
  hideSpend?: boolean;
  hidePeriods?: boolean;
  onStop?: () => void;
}

function AddGoalGate({
  approvers,
  onAdd,
}: NonNullable<DetailsTabProps["addGate"]>) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  const [gate, setGate] = useState<GoalGateDraft>({
    action: "",
    approver: "",
  });
  const approver = approvers.includes(gate.approver)
    ? gate.approver
    : (approvers[0] ?? "");
  const trigger = useRef<HTMLButtonElement>(null);
  const hint = useId();
  return (
    <Disclosure open={open} onOpenChange={setOpen}>
      <DisclosureTrigger ref={trigger} variant="inline" aria-describedby={hint}>
        {t("web.goalPages.details.addGateTrigger")}
      </DisclosureTrigger>
      <small id={hint}>
        {t("web.goalPages.details.addGateHint", { brand: t("brand") })}
      </small>
      <DisclosurePanel>
        <form
          noValidate
          className={css.gateForm}
          onSubmit={(event) => {
            event.preventDefault();
            const action = gate.action.trim();
            if (!action || !approver) return;
            onAdd({ action, approver });
            setGate({ action: "", approver: "" });
            setOpen(false);
            trigger.current?.focus();
          }}
        >
          <GoalGateFields
            value={{ ...gate, approver }}
            approvers={approvers}
            onChange={setGate}
          />
          <Button
            className={css.addGateAction}
            size="page-action"
            type="submit"
            disabled={!gate.action.trim()}
          >
            {t("web.goalPages.details.addAction")}
          </Button>
        </form>
      </DisclosurePanel>
    </Disclosure>
  );
}

export function DetailsTab({
  outcome,
  showHeading = true,
  recorded,
  addGate,
  terms,
  history,
  spend,
  periods,
  hideSpend = false,
  hidePeriods = false,
  onStop,
}: DetailsTabProps) {
  const t = useTranslations();
  const rows: DetailsTabProps["terms"] =
    addGate?.approvers.length && !terms.some(({ id }) => id === "ask_before")
      ? [
          ...terms,
          {
            id: "ask_before",
            label: t("web.goalPages.details.askBefore"),
            value: null,
          },
        ]
      : terms;
  return (
    <section
      className={css.tabBody}
      aria-label={t("web.goalPages.details.detailsLabel")}
    >
      <section>
        {(recorded || showHeading) && (
          <h2 className={css.sectionHeading}>
            {recorded
              ? t("web.goalPages.details.recordedHeading")
              : t("web.goalPages.details.detailsHeading")}
          </h2>
        )}
        <dl className={css.terms}>
          {!recorded && (
            <div>
              <dt>{t("web.goalPages.details.outcome")}</dt>
              <dd>
                {typeof outcome === "string" ? <q>{outcome}</q> : outcome}
              </dd>
            </div>
          )}
          {rows.map(({ id, label, value, inferred, narrow }) => (
            <div key={id ?? label} data-narrow={narrow || undefined}>
              <dt>{label}</dt>
              <dd>
                {value}
                {inferred && (
                  <small>{t("web.goalPages.details.inferred")}</small>
                )}
                {id === "ask_before" && !!addGate?.approvers.length && (
                  <AddGoalGate {...addGate} />
                )}
              </dd>
            </div>
          ))}
        </dl>
      </section>
      {!hideSpend && spend && <GoalSpend {...spend} onStop={onStop} />}
      {hideSpend && !spend && onStop && (
        <div>
          <Button variant="ghost" size="touch" onClick={onStop}>
            {t("web.goalPages.page.howToStopPlain")}
          </Button>
        </div>
      )}
      {!hidePeriods && !!periods?.length && (
        <section aria-label={t("web.goalPages.details.recentPeriods")}>
          <h2 className={css.sectionHeading}>
            {t("web.goalPages.details.recentPeriods")}
          </h2>
          <GoalPeriodsList periods={periods} />
        </section>
      )}
      {!!history?.length && (
        <section
          aria-label={t("web.goalPages.details.versionsAndHistory")}
          data-goal-history=""
        >
          <h2 className={css.sectionHeading}>
            {t("web.goalPages.details.versionsAndHistory")}
          </h2>
          <ol className={css.history}>
            {history.map(({ id: itemId, title, detail }) => (
              <li key={itemId ?? title} className={css.historyRow}>
                {title}
                <small>{detail}</small>
              </li>
            ))}
          </ol>
        </section>
      )}
    </section>
  );
}
