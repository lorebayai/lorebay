import type { ComponentProps, ReactNode } from "react";
import type { CheckPipState } from "@lorebay/ui/check-pips";
import type { TargetReadings } from "@lorebay/ui/target-readings";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import { formats } from "@lorebay/ui/format";
import type { Request } from "../../requests/request";

export type GoalTab = "checks" | "updates" | "work" | "details";
type GoalDialogKind =
  | "check"
  | "change"
  | "confirm"
  | "review"
  | "not-yet"
  | "make-repeat"
  | "drop"
  | "offer"
  | "edit"
  | "stop";
export type GoalDialog = { kind: GoalDialogKind; checkId?: string };

export type StandingOutcome = "held" | "failed" | "update-missing";

export interface StandingPeriod {
  name: string;
  date: string;
  outcome: StandingOutcome;
}

export interface GoalCheck {
  id: string;
  /** The number within its goal, such as "C-2". */
  number?: string;
  title: string;
  state: CheckPipState | "claimed";
  finding: string;
  defaultFinding?: "proof" | "not_checked_yet";
  by?: ProvenanceSegment;
  badge?: { name: string; tint?: 1 | 2 | 3 };
  summary: string;
  defaultSummary?: true;
  observedOn?: string;
  wordingVersion?: string;
  proof?: { href: string; label: string; kind?: "file" };
  /** Additional clickable evidence links on the same determining finding. */
  proofLinks?: readonly { href: string; label: string }[];
  /** The proof to look for, where no link holds it. */
  proofWords?: string;
  /** Attributed required proof shown separately from supplied evidence. */
  proofNeeded?: ReactNode;
  history?: readonly ReactNode[];
  evidence?: readonly string[];
  attachments?: readonly { wordingVersion: string; file: File }[];
  target?: ComponentProps<typeof TargetReadings>;
  canCheck?: boolean;
  decider?: string;
  mayDecide?: boolean;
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

export function elapsedDays(start: string | number, end: string | number) {
  return utcDay(end) - utcDay(start);
}

export function money(locale: string, amount: number, currency = "USD") {
  return formats(locale).money(amount, {
    currency,
    maximumFractionDigits: 2,
    minimumFractionDigits: 0,
  });
}
