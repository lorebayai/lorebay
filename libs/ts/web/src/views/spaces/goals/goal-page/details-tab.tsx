"use client";

import { useLocale } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Icon } from "@lorebay/ui/icon";
import { LineChart, type LineChartProps } from "@lorebay/ui/line-chart";
import { SpendFigure, type SpendFigureProps } from "@lorebay/ui/spend-figure";
import { formats } from "@lorebay/ui/format";
import { useId, useRef, useState, type ReactNode } from "react";
import {
  GoalGateFields,
  type GoalGateDraft,
} from "../new-goal/goal-setup-view";
import {
  elapsedDays,
  money,
  standingPeriodWords,
  utcDay,
  type StandingPeriod,
} from "./goal-model";
import { healthMarks } from "./updates-tab";
import css from "./goal-tabs.module.css";

const periodTones = {
  held: "positive",
  failed: "danger",
  "update-missing": "warning",
} as const;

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

function GoalSpend({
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
  const locale = useLocale();
  const format = (amount: number) => money(locale, amount, currency);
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
      <h2 className={css.sectionHeading}>Agent spend</h2>
      <p>
        {used === undefined
          ? `${format(budget)} budget · nothing reported`
          : `${format(used)} of ${format(budget)} · ${formats(locale, "UTC").monthDay(asOf)}`}
      </p>
      {!!samples.length && (
        <LineChart
          name="Cumulative agent spend"
          points={samples}
          step
          wash={false}
          formatValue={format}
          max={Math.max(budget, used ?? 0, 1)}
          pace={due ? { value: budget, label: "Budget pace" } : undefined}
          span={
            term && term > 0
              ? (Math.max(1, samples.length - 1) * term) / elapsed
              : undefined
          }
          endDate={due && formats(locale, "UTC").monthDay(due)}
          references={[
            { id: "budget", label: "Budget", value: budget, tone: "faint" },
          ]}
        />
      )}
      {burnRate ? (
        <p>{burnRate}</p>
      ) : (
        projected && (
          <p>
            At this pace the budget runs out{" "}
            {formats(locale, "UTC").monthDay(projected)}
            {daysBefore !== undefined &&
              daysBefore > 0 &&
              `, ${String(daysBefore)} d before the deadline`}{" "}
            · straight-line projection.
          </p>
        )
      )}
      {reports.map((report) => (
        <SpendFigure key={report.agent.name} {...report} />
      ))}
      {used !== undefined && <p>Reported by agents</p>}
      {onStop && (
        <div>
          <Button variant="ghost" size="touch" onClick={onStop}>
            How to stop {agent}
          </Button>
        </div>
      )}
    </section>
  );
}

export interface DetailsTabProps {
  outcome: string;
  showHeading?: boolean;
  /** Recorded terms include the outcome in their supplied order. */
  recorded?: boolean;
  addGate?: {
    approvers: readonly string[];
    onAdd: (gate: GoalGateDraft) => void;
  };
  terms: readonly {
    id?: "ask_before";
    label: string;
    value: ReactNode;
    inferred?: boolean;
    narrow?: boolean;
  }[];
  history?: readonly { title: string; detail: ReactNode }[];
  spend?: Omit<GoalSpendProps, "onStop">;
  periods?: readonly StandingPeriod[];
  onStop?: () => void;
}

function AddGoalGate({
  approvers,
  onAdd,
}: NonNullable<DetailsTabProps["addGate"]>) {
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
        Add an action agents must ask about
      </DisclosureTrigger>
      <small id={hint}>
        Agents ask before these; Lorebay can&apos;t prevent the action.
      </small>
      <DisclosurePanel>
        <form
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
            Add action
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
  onStop,
}: DetailsTabProps) {
  const locale = useLocale();
  const rows: DetailsTabProps["terms"] =
    addGate?.approvers.length && !terms.some(({ id }) => id === "ask_before")
      ? [...terms, { id: "ask_before", label: "Ask before", value: null }]
      : terms;
  return (
    <section className={css.tabBody} aria-label="Details">
      <section>
        {(recorded || showHeading) && (
          <h2 className={css.sectionHeading}>
            {recorded ? "What the agent recorded" : "Goal details"}
          </h2>
        )}
        <dl className={css.terms}>
          {!recorded && (
            <div>
              <dt>Outcome</dt>
              <dd>
                <q>{outcome}</q>
              </dd>
            </div>
          )}
          {rows.map(({ id, label, value, inferred, narrow }) => (
            <div key={id ?? label} data-narrow={narrow || undefined}>
              <dt>{label}</dt>
              <dd>
                {value}
                {inferred && <small> · Inferred</small>}
                {id === "ask_before" && !!addGate?.approvers.length && (
                  <AddGoalGate {...addGate} />
                )}
              </dd>
            </div>
          ))}
        </dl>
      </section>
      {spend && <GoalSpend {...spend} onStop={onStop} />}
      {!!periods?.length && (
        <section aria-label="Recent periods">
          <h2 className={css.sectionHeading}>Recent periods</h2>
          <ol className={css.history}>
            {periods
              .slice()
              .reverse()
              .map(({ name, date, outcome }) => (
                <li key={name} className={css.historyRow}>
                  <span>
                    {name}{" "}
                    <small>{formats(locale, "UTC").monthDay(date)}</small>
                  </span>
                  <span
                    className={css.updateHealth}
                    data-tone={periodTones[outcome]}
                  >
                    <Icon icon={healthMarks[periodTones[outcome]]} />
                    {standingPeriodWords[outcome]}
                  </span>
                </li>
              ))}
          </ol>
        </section>
      )}
      {!!history?.length && (
        <section aria-label="Versions and history" data-goal-history="">
          <h2 className={css.sectionHeading}>Versions and history</h2>
          <ol className={css.history}>
            {history.map(({ title, detail }) => (
              <li key={title} className={css.historyRow}>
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
