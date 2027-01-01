import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type {
  ChangeSummaryAgent,
  ChangeSummaryRecipient,
  ImpactFigure,
  ImpactRow,
  ImpactSummaryProps,
} from "@lorebay/ui/change-summary";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import type { NamedDepartureWork } from "../api/accounts";
import { basedRouteHref, namespacedHref } from "./route-navigation";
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
): ImpactRow[] {
  return items
    .filter((item) => item.title)
    .map((item) => ({
      id: `${kind}:${item.id}`,
      label: item.title,
      href: departureHref(webBase, namespace, item.space_slug, {
        kind,
        key: item.key,
      }),
    }));
}

function takeoverImpact(
  t: Translate,
  format: Formats,
  recipients: readonly ChangeSummaryRecipient[],
) {
  const takeovers = recipients.map(({ person, items }) => {
    const requests = items.filter(({ kind }) => kind === "requests");
    const rows: ImpactRow[] = items
      .filter(({ kind }) => kind !== "requests")
      .map((item) => ({
        id: item.id,
        label: item.label,
        href: item.href,
        detail:
          item.kind === "goal" || item.kind === "space"
            ? t("web.changeSummary.impactTag", { kind: item.kind })
            : undefined,
      }));
    if (requests.length > 0) {
      rows.push({
        id: "open-requests",
        label: t("web.changeSummary.openRequests"),
        detail: format.number(
          requests.reduce((count, item) => count + (item.count ?? 1), 0),
        ),
        href: requests.length === 1 ? requests[0]?.href : undefined,
      });
    }
    return { ...person, rows };
  });
  const firstNames = recipients.map(({ person }) =>
    personFirstName(person.name),
  );
  const access = recipients.flatMap(({ person, items }) =>
    items
      .filter((item) => item.gainsAccess)
      .map((item) => {
        const firstName = personFirstName(person.name);
        return {
          id: `${person.id}:${item.id}`,
          label: person.isYou
            ? t("web.changeSummary.you")
            : firstNames.filter((name) => name === firstName).length > 1
              ? person.name
              : firstName,
          detail:
            item.kind === "private_spaces"
              ? t("web.changeSummary.privateSpace", { count: item.count ?? 1 })
              : item.label,
          detailHref: item.href,
        };
      }),
  );
  return { takeovers, access };
}

type DepartureFigure = {
  id: FigureKind;
  count: number;
  rows?: readonly ImpactRow[];
  privateCount?: number;
  unnamedCount?: number;
};

function figureRows(
  t: Translate,
  format: Formats,
  main: DepartureFigure,
  folded: readonly DepartureFigure[],
): ImpactFigure {
  const overflowRows: ImpactRow[] = [];
  const summaryRows: ImpactRow[] = [];
  for (const extra of folded) {
    const tag = t("web.changeSummary.impactTag", { kind: extra.id });
    for (const row of extra.rows ?? []) {
      overflowRows.push({
        ...row,
        detail:
          typeof row.detail === "string"
            ? format.list([row.detail, tag], "dot")
            : tag,
      });
    }
    if (extra.unnamedCount) {
      summaryRows.push({
        id: `${extra.id}:count`,
        label: t("web.changeSummary.impactLabel", {
          kind: extra.id,
          count: extra.unnamedCount,
        }),
        detail: format.number(extra.unnamedCount),
      });
    }
  }
  const privateLosses = [main, ...folded].flatMap(
    ({ id, privateCount: count }) => {
      if (!count) return [];
      const consequence = format.list(
        [
          format.number(count),
          t("web.changeSummary.impactLabel", { kind: id, count }),
        ],
        "dot",
      );
      return [{ id, count, consequence }];
    },
  );
  if (privateLosses.length > 0) {
    const onlyLoss = privateLosses.length === 1 ? privateLosses[0] : undefined;
    summaryRows.push({
      id: `${main.id}:private`,
      label: t("web.changeSummary.inPrivateSpaces"),
      detail:
        onlyLoss?.id === main.id ? (
          format.number(onlyLoss.count)
        ) : onlyLoss?.id === "withdrawn" ? (
          t("web.changeSummary.withdrawn", { count: onlyLoss.count })
        ) : (
          <>
            <span aria-hidden="true">
              {format.list(
                privateLosses.map(({ id, count, consequence }) => (
                  <bdi key={id}>
                    {id === "needsAgent" || id === "needsPerson"
                      ? consequence
                      : t("web.changeSummary.count", { kind: id, count })}
                  </bdi>
                )),
                "comma",
              )}
            </span>
            <VisuallyHidden>
              {format.list(
                privateLosses.map(({ consequence }) => consequence),
                "comma",
              )}
            </VisuallyHidden>
          </>
        ),
    });
  }
  return {
    id: main.id,
    count: main.count,
    label: t("web.changeSummary.impactLabel", {
      kind: main.id,
      count: main.count,
    }),
    tone:
      main.id === "needsAgent" || main.id === "needsPerson"
        ? "muted"
        : undefined,
    rows: main.rows,
    overflowRows,
    summaryRows,
  };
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
    unassignedPrivate = 0,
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
    unassignedPrivate?: number;
    unassignedRows?: readonly (ImpactRow & { count?: number })[];
  },
): ImpactSummaryProps {
  const total = sumChangeWork([...agents, privateWork]);
  const requestRows = [
    ...agents.flatMap((agent) =>
      namedImpactRows(
        webBase,
        agent.namespace,
        "request",
        agent.withdrawnRequests,
      ),
    ),
    ...withdrawals.flatMap((group) =>
      namedImpactRows(webBase, group.namespace, "request", group.requests),
    ),
  ];
  const returnedRows = agents.flatMap((agent) => [
    ...namedImpactRows(webBase, agent.namespace, "task", agent.returnedTasks),
    ...namedImpactRows(webBase, agent.namespace, "goal", agent.releasedGoals),
  ]);
  const privateAgents =
    (privateWork.plannedTasksReturned ?? 0) + (privateWork.goalsReleased ?? 0);
  const needsAgentCount = total.plannedTasksReturned + total.goalsReleased;
  const withdrawnCount =
    total.requestsWithdrawn +
    withdrawals.reduce((sum, group) => sum + group.count, 0);
  const privateWithdrawn = privateWork.requestsWithdrawn ?? 0;
  const withdrawn: DepartureFigure = {
    id: "withdrawn",
    count: withdrawnCount,
    rows: requestRows,
    privateCount: privateWithdrawn,
    unnamedCount: Math.max(
      0,
      withdrawnCount - privateWithdrawn - requestRows.length,
    ),
  };
  const losses: DepartureFigure[] = [
    { id: "spaces", count: spaces?.count ?? 0, rows: spaces?.rows },
    total.tasksCanceled > 0
      ? {
          id: "tasks",
          count: total.tasksCanceled,
          rows: agents.flatMap((agent) =>
            namedImpactRows(
              webBase,
              agent.namespace,
              "task",
              agent.canceledTasks,
            ),
          ),
          privateCount: privateWork.tasksCanceled,
        }
      : withdrawn,
    {
      id: "agents",
      count: agents.length + personalAgents,
      rows: agents.map((agent) => {
        const href =
          agent.namespace &&
          basedRouteHref(webBase, "agent", { name: agent.id });
        return {
          id: `agent:${agent.id}`,
          label: agent.name,
          agent: { name: agent.name, harness: agent.harness, tone: agent.tone },
          href: href
            ? namespacedHref(webBase, href, agent.namespace)
            : undefined,
        };
      }),
    },
    {
      id: "needsAgent",
      count: needsAgentCount,
      rows: returnedRows,
      privateCount: privateAgents,
      unnamedCount: Math.max(
        0,
        needsAgentCount - privateAgents - returnedRows.length,
      ),
    },
    {
      id: "needsPerson",
      count: unassigned,
      rows: unassignedRows.map((row) => ({
        ...row,
        detail: format.number(row.count ?? 1),
      })),
      privateCount: unassignedPrivate,
      unnamedCount: Math.max(
        0,
        unassigned -
          unassignedPrivate -
          unassignedRows.reduce((sum, row) => sum + (row.count ?? 1), 0),
      ),
    },
  ];
  const present = losses.filter(({ count }) => count > 0);
  const shown = present.slice(0, 3);
  const overflow = present.slice(3);
  // Without a canceled or withdrawn figure, the last visible figure holds overflow.
  const expanded =
    shown.find(({ id }) => id === "tasks" || id === "withdrawn") ??
    shown.at(-1);
  if (total.tasksCanceled > 0 && withdrawn.count > 0) overflow.push(withdrawn);
  const figures = shown.map((figure) =>
    figureRows(t, format, figure, figure === expanded ? overflow : []),
  );
  return { figures, ...takeoverImpact(t, format, recipients) };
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
