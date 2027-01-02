export type Period = "day" | "week" | "two_weeks" | "month";

const periodDays = { day: 1, week: 7, two_weeks: 14 } as const;

// The server ends the first period the same number of days, or one clamped month, after today.
export function firstPeriodEnd(today: string, period: Period): string {
  const date = new Date(`${today}T00:00:00Z`);
  if (period === "month") {
    const day = date.getUTCDate();
    date.setUTCMonth(date.getUTCMonth() + 2, 0);
    date.setUTCDate(Math.min(day, date.getUTCDate()));
  } else {
    date.setUTCDate(date.getUTCDate() + periodDays[period]);
  }
  return date.toISOString().slice(0, 10);
}
