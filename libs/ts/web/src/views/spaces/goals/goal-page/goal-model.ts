import type { ComponentProps } from "react";
import type { CheckPipState } from "@lorebay/ui/check-pips";
import type { TargetReadings } from "@lorebay/ui/target-readings";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import type { Request } from "../../requests/request";

export type GoalTab = "checks" | "updates" | "work" | "details";
type GoalDialogKind =
  | "check"
  | "change"
  | "confirm"
  | "review"
  | "not-yet"
  | "drop"
  | "offer"
  | "edit"
  | "stop";
export type GoalDialog = { kind: GoalDialogKind; checkId?: string };

export const standingPeriodWords = {
  held: "Held",
  failed: "Failed",
  "update-missing": "Update missing",
};

export interface StandingPeriod {
  name: string;
  date: string;
  outcome: keyof typeof standingPeriodWords;
}

export interface GoalCheck {
  id: string;
  title: string;
  state: CheckPipState | "claimed";
  finding: string;
  by?: ProvenanceSegment;
  badge?: { name: string; tint?: 1 | 2 | 3 };
  summary: string;
  observedOn?: string;
  wordingVersion?: string;
  proof?: { href: string; label: string };
  history?: readonly string[];
  evidence?: readonly string[];
  attachments?: readonly { wordingVersion: string; file: File }[];
  target?: ComponentProps<typeof TargetReadings>;
  canCheck?: boolean;
  decider?: string;
}

export function sameCheckReview(
  previous: readonly GoalCheck[],
  current: readonly GoalCheck[],
) {
  return (
    previous.length === current.length &&
    previous.every((check, index) => {
      const next = current[index];
      if (!next) return false;
      const agent = check.by?.kind === "agent" ? check.by : undefined;
      const nextAgent = next.by?.kind === "agent" ? next.by : undefined;
      return (
        check.id === next.id &&
        check.title === next.title &&
        check.wordingVersion === next.wordingVersion &&
        check.state === next.state &&
        check.finding === next.finding &&
        check.observedOn === next.observedOn &&
        check.proof?.href === next.proof?.href &&
        check.proof?.label === next.proof?.label &&
        check.badge?.name === next.badge?.name &&
        check.badge?.tint === next.badge?.tint &&
        check.by?.kind === next.by?.kind &&
        (check.by?.kind !== "channel" ||
          (next.by?.kind === "channel" && check.by.text === next.by.text)) &&
        agent?.name === nextAgent?.name &&
        agent?.harness?.harness === nextAgent?.harness?.harness &&
        agent?.harness?.provenance === nextAgent?.harness?.provenance
      );
    })
  );
}

const rank = {
  failed: 0,
  cleared: 1,
  claimed: 2,
  unchecked: 3,
  passed: 4,
  says: 2,
  proposed: 3,
  frozen: 4,
};

export function remainingChecks(checks: readonly GoalCheck[]) {
  return checks
    .filter(({ state }) => state !== "passed")
    .sort((a, b) => rank[a.state] - rank[b.state]);
}

export function sortWaiting(requests: readonly Request[]) {
  return [...requests].sort(
    (a, b) =>
      Number(Boolean(b.blocking)) - Number(Boolean(a.blocking)) ||
      b.minutes - a.minutes,
  );
}

const dayMilliseconds = 86_400_000;

const shortMonths = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];

export function goalDate(
  value: string | undefined,
  reference: string | number,
) {
  if (!value) return undefined;
  const day = /^\d{4}-\d{2}-\d{2}(?:$|T)/u.test(value) && value.slice(0, 10);
  if (day && Number.isFinite(Date.parse(value))) return day;
  const match = /^([A-Za-z]{3}) (\d{1,2})$/u.exec(value);
  const month = shortMonths.indexOf(match?.[1] ?? "");
  if (month < 0) return undefined;
  const year = new Date(reference).getUTCFullYear();
  if (!Number.isFinite(year)) return undefined;
  const date = new Date(Date.UTC(year, month, Number(match?.[2])));
  return date.getUTCMonth() === month
    ? date.toISOString().slice(0, 10)
    : undefined;
}

export function utcDay(value: string | number) {
  return Math.floor(new Date(value).getTime() / dayMilliseconds);
}

export function dateLabel(locale: string, date: string) {
  return new Intl.DateTimeFormat([locale, "en"], {
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  }).format(new Date(date));
}

export function elapsedDays(start: string | number, end: string | number) {
  return utcDay(end) - utcDay(start);
}

export function money(locale: string, amount: number, currency = "USD") {
  return new Intl.NumberFormat([locale, "en"], {
    style: "currency",
    currency,
    maximumFractionDigits: 2,
    minimumFractionDigits: 0,
  }).format(amount);
}
