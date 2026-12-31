import { Icon } from "@lorebay/ui/icon";
import type { ConfirmDialogRow } from "@lorebay/ui/confirm-dialog";
import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type {
  ChangeSummaryAgent,
  ChangeSummaryRecipient,
} from "@lorebay/ui/change-summary";
import { ArrowRight, Ban, Lock, type LucideIcon } from "lucide-react";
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
  stops: { label: string; value: string; detail?: string },
): ConfirmDialogRow[] {
  const facts: ConfirmDialogRow[] = [];
  function add(
    icon: LucideIcon,
    label: string,
    value: string,
    id: string,
    detail?: string,
  ) {
    if (!label) return;
    const warning = id === "private-access" ? styles.warning : undefined;
    facts.push([
      <span className={styles.label} data-detail={detail ? "" : undefined}>
        <Icon icon={icon} className={warning} />
        <span className={styles.labelText}>
          <bdi className={warning}>{label}</bdi>
          {detail && <bdi>{detail}</bdi>}
        </span>
      </span>,
      value && <bdi className={warning}>{value}</bdi>,
      id,
    ]);
  }
  if (access) add(Lock, access.label, access.value, "private-access");
  add(ArrowRight, passes.label, passes.value, "passes");
  add(Ban, stops.label, stops.value, "stops", stops.detail);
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

function changeWorkLines(t: Translate, work: ChangeWork) {
  const {
    tasksCanceled = 0,
    requestsWithdrawn = 0,
    plannedTasksReturned = 0,
    goalsReleased = 0,
  } = work;
  return [
    tasksCanceled > 0 &&
      t("web.changeSummary.canceled", { count: tasksCanceled }),
    requestsWithdrawn > 0 &&
      t("web.changeSummary.withdrawn", { count: requestsWithdrawn }),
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
  unassigned: number,
  accessLine?: string,
) {
  const totalWork = sumChangeWork([...agents, otherWork]);
  const additionalCounts =
    unassigned > 0
      ? [t("web.changeSummary.unassigned", { count: unassigned })]
      : [];
  const [single] = agents;
  const individual = agents.length === 1 && single;
  return {
    agents,
    agentWork: individual ? changeWorkLines(t, individual) : undefined,
    counts: [
      ...changeWorkLines(t, individual ? otherWork : totalWork),
      ...additionalCounts,
    ],
    totalWork,
    unassigned,
    accessLine,
  };
}

export function closedChangeStops(
  t: Translate,
  format: Formats,
  { agents, totalWork, unassigned }: ReturnType<typeof changeStops>,
) {
  const {
    tasksCanceled,
    requestsWithdrawn,
    plannedTasksReturned,
    goalsReleased,
  } = totalWork;
  const [single] = agents;
  const stopped = [
    agents.length === 1 && single?.name
      ? `\u2068${single.name}\u2069`
      : agents.length > 0
        ? t("web.changeSummary.count", { kind: "agents", count: agents.length })
        : "",
    tasksCanceled > 0 &&
      t("web.changeSummary.count", { kind: "tasks", count: tasksCanceled }),
    requestsWithdrawn > 0 &&
      t("web.changeSummary.count", {
        kind: "requests",
        count: requestsWithdrawn,
      }),
  ].filter((item): item is string => Boolean(item));
  const stoppedCount = agents.length + tasksCanceled + requestsWithdrawn;
  const needsAgent = plannedTasksReturned + goalsReleased;
  const work = format.list(
    [
      plannedTasksReturned > 0 &&
        t("web.changeSummary.count", {
          kind: "plannedTasks",
          count: plannedTasksReturned,
        }),
      goalsReleased > 0 &&
        t("web.changeSummary.count", { kind: "goals", count: goalsReleased }),
    ].filter((item): item is string => Boolean(item)),
    "and",
  );
  const reassignment =
    needsAgent > 0
      ? t("web.changeSummary.needsAgentShort", {
          items: work,
          count: needsAgent,
        })
      : "";
  const remaining = format.list(
    [
      reassignment,
      unassigned > 0 &&
        t("web.changeSummary.unassigned", { count: unassigned }),
    ].filter((item): item is string => Boolean(item)),
    "dot",
  );
  const stoppedClause =
    stoppedCount > 0
      ? t("web.changeSummary.stopClause", {
          items: format.list(stopped, "and"),
          count: stoppedCount,
        })
      : "";
  const clauses = [
    stoppedClause,
    reassignment,
    unassigned > 0 &&
      t("web.changeSummary.unassignedClause", { count: unassigned }),
  ].filter((item): item is string => Boolean(item));
  return {
    fact:
      stoppedCount > 0
        ? {
            label: format.list(stopped, "comma"),
            value: t("web.changeSummary.stop"),
            detail: remaining,
          }
        : { label: remaining, value: "" },
    phone: clauses
      .map((work) => t("web.changeSummary.effects", { work }))
      .join(" "),
  };
}
