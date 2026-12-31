"use client";

import { useLocale, useTranslations } from "#translator";
import { formats } from "@lorebay/ui/format";
import type { StandingPeriod } from "./goal-model";
import css from "./goal-page-view.module.css";

function shortTick(date: string, prevDate: string | undefined, locale: string) {
  const fmt = formats(locale, "UTC");
  const full = fmt.monthDay(date);
  if (!prevDate) return full;
  const currentMonth = new Date(date).getUTCMonth();
  const prevMonth = new Date(prevDate).getUTCMonth();
  if (currentMonth === prevMonth) {
    return String(new Date(date).getUTCDate());
  }
  return full;
}

export function GoalPeriods({
  periods,
  phone,
}: {
  periods: readonly StandingPeriod[];
  phone: boolean;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const recent = periods.slice(-8);
  if (!recent.length) return null;
  const held = recent.filter(({ outcome }) => outcome === "held").length;
  const failed = recent.filter(({ outcome }) => outcome === "failed").length;
  const first = recent[0];
  const last = recent[recent.length - 1];
  const fmt = formats(locale, "UTC");
  const ariaLabel = t("web.goalPages.page.periodsAriaLabel", {
    totalNumber: recent.length,
    passed: fmt.number(held),
    total: fmt.number(recent.length),
    hasFailed: failed > 0 ? "yes" : "no",
    failed: fmt.number(failed),
  });
  return (
    <div
      className={css.periods}
      data-phone={phone || undefined}
      role="img"
      aria-label={ariaLabel}
    >
      <div className={css.periodBars} aria-hidden="true">
        {recent.map((period, index) => (
          <div className={css.periodCol} key={period.name}>
            <span className={css.periodBar} data-outcome={period.outcome} />
            {!phone && (
              <span className={css.periodDate}>
                {shortTick(period.date, recent[index - 1]?.date, locale)}
              </span>
            )}
          </div>
        ))}
      </div>
      {phone && first && last && (
        <div className={css.periodEnds} aria-hidden="true">
          <span>{fmt.monthDay(first.date)}</span>
          <span>{fmt.monthDay(last.date)}</span>
        </div>
      )}
    </div>
  );
}
