import { Icon } from "@lorebay/ui/icon";
import type { ConfirmDialogRow } from "@lorebay/ui/confirm-dialog";
import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type {
  ChangeSummaryAgent,
  ChangeSummaryRecipient,
} from "@lorebay/ui/change-summary";
import { ArrowRight, Lock, Square, type LucideIcon } from "lucide-react";
import styles from "./change-summary-facts.module.css";

export function visiblePrivateAccess(
  recipients: readonly ChangeSummaryRecipient[],
) {
  for (const { person, items } of recipients) {
    const space = items.find(
      (item) => item.kind === "space" && item.gainsAccess,
    );
    if (space) return { person, space };
  }
}

export function changeSummaryFacts(
  access: { label: string; value: string } | undefined,
  passes: { label: string; value: string },
  stops: { label: string; value: string },
): ConfirmDialogRow[] {
  const facts: ConfirmDialogRow[] = [];
  function add(icon: LucideIcon, label: string, value: string, id: string) {
    if (!label) return;
    const warning = id === "private-access" ? styles.warning : undefined;
    facts.push([
      <span className={styles.label}>
        <Icon icon={icon} className={warning} />
        <bdi className={warning}>{label}</bdi>
      </span>,
      <bdi className={warning}>{value}</bdi>,
      id,
    ]);
  }
  if (access) add(Lock, access.label, access.value, "private-access");
  add(ArrowRight, passes.label, passes.value, "passes");
  add(Square, stops.label, stops.value, "stops");
  return facts;
}

export function changeAccessLine(
  t: Translate,
  format: Formats,
  { signIns = 0, cliSignIns = 0, tokens = 0, webhooks = 0 },
) {
  const entries = [
    signIns > 0 && t("web.changeSummary.signIns", { count: signIns }),
    cliSignIns > 0 && t("web.changeSummary.cliSignIns", { count: cliSignIns }),
    tokens > 0 && t("web.changeSummary.tokens", { count: tokens }),
    webhooks > 0 && t("web.changeSummary.webhooks", { count: webhooks }),
  ].filter(Boolean) as string[];
  const total = signIns + cliSignIns + tokens + webhooks;
  return total
    ? t("web.changeSummary.accessEnds", {
        entries: format.list(entries, "and"),
        total,
      })
    : undefined;
}

export type ChangeWork = {
  tasksCanceled?: number;
  requestsWithdrawn?: number;
  plannedTasksReturned?: number;
  goalsReleased?: number;
};

export function sumChangeWork(
  entries: readonly ChangeWork[],
): Required<ChangeWork> {
  return entries.reduce<Required<ChangeWork>>(
    (sum, item) => ({
      tasksCanceled: sum.tasksCanceled + (item.tasksCanceled ?? 0),
      requestsWithdrawn: sum.requestsWithdrawn + (item.requestsWithdrawn ?? 0),
      plannedTasksReturned:
        sum.plannedTasksReturned + (item.plannedTasksReturned ?? 0),
      goalsReleased: sum.goalsReleased + (item.goalsReleased ?? 0),
    }),
    {
      tasksCanceled: 0,
      requestsWithdrawn: 0,
      plannedTasksReturned: 0,
      goalsReleased: 0,
    },
  );
}

function changeWorkLines(t: Translate, work: ChangeWork, clause = false) {
  const {
    tasksCanceled = 0,
    requestsWithdrawn = 0,
    plannedTasksReturned = 0,
    goalsReleased = 0,
  } = work;
  return [
    tasksCanceled > 0 &&
      t(
        clause
          ? "web.changeSummary.canceledClause"
          : "web.changeSummary.canceled",
        { count: tasksCanceled },
      ),
    requestsWithdrawn > 0 &&
      t(
        clause
          ? "web.changeSummary.withdrawnClause"
          : "web.changeSummary.withdrawn",
        { count: requestsWithdrawn },
      ),
    (plannedTasksReturned > 0 || goalsReleased > 0) &&
      t("web.changeSummary.needsAgent", {
        tasks: plannedTasksReturned,
        goals: goalsReleased,
      }),
  ].filter(Boolean) as string[];
}

export function changeStops(
  t: Translate,
  agents: readonly (ChangeSummaryAgent & ChangeWork)[],
  otherWork: ChangeWork,
  additionalCounts: readonly string[],
  accessLine?: string,
) {
  const totalWork = sumChangeWork([...agents, otherWork]);
  const totals = changeWorkLines(t, totalWork);
  const [single] = agents;
  const individual = agents.length === 1 && single;
  return {
    agents,
    agentWork: individual ? changeWorkLines(t, individual) : undefined,
    counts: [
      ...(individual ? changeWorkLines(t, otherWork) : totals),
      ...additionalCounts,
    ],
    totalCounts: [...totals, ...additionalCounts],
    phoneCounts: [...changeWorkLines(t, totalWork, true), ...additionalCounts],
    accessLine,
  };
}
