import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type {
  ChangeSummaryAgent,
  ChangeSummaryRecipient,
  ImpactFigure,
  ImpactRow,
  ImpactSummaryProps,
} from "@lorebay/ui/change-summary";
import type { NamedDepartureWork } from "../api/accounts";
import { basedRouteHref } from "./route-navigation";
import { personFirstName } from "@lorebay/ui/person-initials";

type ImpactAgent = ChangeWork & {
  id: string;
  name: string;
  harness?: string;
  tone?: NonNullable<ImpactRow["agent"]>["tone"];
  namespace?: string;
  canceledTasks?: readonly NamedDepartureWork[];
  returnedTasks?: readonly NamedDepartureWork[];
  releasedGoals?: readonly NamedDepartureWork[];
  withdrawnRequests?: readonly NamedDepartureWork[];
};

type NamedWithdrawal = {
  namespace?: string;
  requests?: readonly NamedDepartureWork[];
  count: number;
};

export function departureHref(
  webBase: string,
  namespace: string | undefined,
  space: string | null | undefined,
  record?: { kind: "task" | "goal" | "request"; key?: string | null },
) {
  if (!namespace || !space || (record && !record.key)) return undefined;
  return record?.key
    ? basedRouteHref(webBase, record.kind, {
        namespace,
        space,
        key: record.key,
      })
    : basedRouteHref(webBase, "space", { namespace, space });
}

type FigureKind =
  "spaces" | "tasks" | "agents" | "needsAgent" | "needsPerson" | "withdrawn";

function namedImpactRows(
  webBase: string,
  namespace: string | undefined,
  kind: "task" | "goal" | "request",
  items: readonly NamedDepartureWork[] = [],
  detail?: string,
): ImpactRow[] {
  return items
    .filter((item) => item.title)
    .map((item) => ({
      id: `${kind}:${item.id}`,
      label: item.title,
      detail,
      href: departureHref(webBase, namespace, item.space_slug, {
        kind,
        key: item.key,
      }),
    }));
}

function withPrivateImpact(
  t: Translate,
  format: Formats,
  rows: readonly ImpactRow[],
  count: number,
) {
  return count > 0 && rows.length > 0
    ? [
        ...rows,
        {
          id: "private",
          label: t("web.changeSummary.inPrivateSpaces"),
          detail: format.number(count),
        },
      ]
    : rows;
}

function takeoverImpact(
  t: Translate,
  recipients: readonly ChangeSummaryRecipient[],
) {
  const takeovers = recipients.map(({ person, items }) => ({
    ...person,
    rows: items.map((item) => ({
      id: item.id,
      label: item.label,
      href: item.href,
      detail:
        item.kind === "goal" || item.kind === "space"
          ? t("web.changeSummary.impactTag", { kind: item.kind })
          : undefined,
    })),
  }));
  const firstNames = recipients.map(({ person }) =>
    personFirstName(person.name),
  );
  const access = recipients.flatMap(({ person, items }) =>
    items
      .filter((item) => item.gainsAccess)
      .map((item) => ({
        id: `${person.id}:${item.id}`,
        label:
          firstNames.filter((name) => name === personFirstName(person.name))
            .length > 1
            ? person.name
            : personFirstName(person.name),
        detail:
          item.kind === "private_spaces"
            ? t("web.changeSummary.aPrivateSpace")
            : item.label,
        href: item.href,
      })),
  );
  return { takeovers, access };
}

export function buildImpactSummaryModel(
  t: Translate,
  format: Formats,
  {
    webBase,
    agents,
    privateWork,
    withdrawals = [],
    recipients,
    spaces,
    personalAgents = 0,
    unassigned = 0,
    unassignedRows = [],
  }: {
    webBase: string;
    agents: readonly ImpactAgent[];
    privateWork: ChangeWork;
    withdrawals?: readonly NamedWithdrawal[];
    recipients: readonly ChangeSummaryRecipient[];
    spaces?: { count: number; rows: readonly ImpactRow[] };
    personalAgents?: number;
    unassigned?: number;
    unassignedRows?: readonly ImpactRow[];
  },
): ImpactSummaryProps {
  const total = sumChangeWork([...agents, privateWork]);
  const withdrawnCount =
    total.requestsWithdrawn +
    withdrawals.reduce((sum, item) => sum + item.count, 0);
  const withdrawn = t("web.changeSummary.impactTag", { kind: "withdrawn" });
  const needsAgent = t("web.changeSummary.impactTag", { kind: "needsAgent" });
  const needsPerson = t("web.changeSummary.impactTag", { kind: "needsPerson" });
  const figures: ImpactFigure[] = [];
  const add = (
    kind: FigureKind,
    count: number,
    rows: readonly ImpactRow[] = [],
  ) => {
    if (count <= 0) return;
    figures.push({
      id: kind,
      count,
      label: t("web.changeSummary.impactLabel", { kind, count }),
      tone:
        kind === "needsAgent" || kind === "needsPerson" ? "muted" : undefined,
      rows,
    });
  };
  const requestRows = [...agents, ...withdrawals].flatMap((entry) =>
    namedImpactRows(
      webBase,
      entry.namespace,
      "request",
      "id" in entry ? entry.withdrawnRequests : entry.requests,
      withdrawn,
    ),
  );
  const agentRows = agents.flatMap((agent) => [
    ...namedImpactRows(
      webBase,
      agent.namespace,
      "task",
      agent.returnedTasks,
      needsAgent,
    ),
    ...namedImpactRows(
      webBase,
      agent.namespace,
      "goal",
      agent.releasedGoals,
      needsAgent,
    ),
  ]);
  const privateAgents =
    (privateWork.plannedTasksReturned ?? 0) + (privateWork.goalsReleased ?? 0);
  const needsAgentCount = total.plannedTasksReturned + total.goalsReleased;
  const firstCount =
    Number(Boolean(spaces?.count)) +
    Number(total.tasksCanceled > 0) +
    Number(agents.length + personalAgents > 0);
  const agentFits = firstCount < 3;
  const personFits = firstCount + Number(agentFits && needsAgentCount > 0) < 3;
  if (spaces) add("spaces", spaces.count, spaces.rows);
  add(
    "tasks",
    total.tasksCanceled,
    withPrivateImpact(
      t,
      format,
      [
        ...agents.flatMap((agent) =>
          namedImpactRows(
            webBase,
            agent.namespace,
            "task",
            agent.canceledTasks,
          ),
        ),
        ...(!agentFits ? agentRows : []),
        ...(!personFits
          ? unassignedRows.map((row) => ({ ...row, detail: needsPerson }))
          : []),
        ...requestRows,
      ],
      (privateWork.tasksCanceled ?? 0) +
        (privateWork.requestsWithdrawn ?? 0) +
        (!agentFits ? privateAgents : 0),
    ),
  );
  add(
    "agents",
    agents.length + personalAgents,
    agents.map((agent) => ({
      id: `agent:${agent.namespace ?? ""}:${agent.id}`,
      label: agent.name,
      agent: { name: agent.name, harness: agent.harness, tone: agent.tone },
      href: basedRouteHref(webBase, "agent", { name: agent.id }),
    })),
  );
  if (total.tasksCanceled === 0)
    add(
      "withdrawn",
      withdrawnCount,
      withPrivateImpact(
        t,
        format,
        requestRows,
        privateWork.requestsWithdrawn ?? 0,
      ),
    );
  add(
    "needsAgent",
    needsAgentCount,
    withPrivateImpact(t, format, agentRows, privateAgents),
  );
  add("needsPerson", unassigned, unassignedRows);
  return { figures, ...takeoverImpact(t, recipients) };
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
  const reassignment =
    stoppedCount === 0 && needsAgent > 0
      ? t("web.changeSummary.needsAgentShort", {
          items: format.list(
            [
              plannedTasksReturned > 0 &&
                t("web.changeSummary.count", {
                  kind: "plannedTasks",
                  count: plannedTasksReturned,
                }),
              goalsReleased > 0 &&
                t("web.changeSummary.count", {
                  kind: "goals",
                  count: goalsReleased,
                }),
            ].filter((item): item is string => Boolean(item)),
            "and",
          ),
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
          }
        : { label: remaining, value: "" },
    phone: clauses
      .map((work) => t("web.changeSummary.effects", { work }))
      .join(" "),
  };
}
