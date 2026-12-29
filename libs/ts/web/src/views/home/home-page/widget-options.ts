import type { Translate } from "@lorebay/ui/messages";
import type { WidgetKind } from "./catalog";
import type { HomePageViewProps } from "./home-page-view";
import { healthWords } from "./model";
import {
  agentInSpace,
  signInAgents,
  toolStateLabel,
  toolStates,
} from "./widget-order";
import { requestKindText } from "./widgets";

export type Option = { value: string; label: string };
export type Filter = { key: string; label: string; options: readonly Option[] };
export type Preferences = {
  order: string;
  /** Undefined uses the layout’s saved scope, while an empty string selects all spaces. */
  space?: string;
  filters: Readonly<Record<string, string>>;
};
export const defaultPreferences: Preferences = {
  order: "default",
  filters: {},
};

function orderOptions(
  t: Translate,
): Partial<Record<WidgetKind, readonly Option[]>> {
  const bySpace = t("web.home.widgetOptions.orders.bySpace");
  return {
    waiting: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.waitingBlocking"),
      },
      {
        value: "oldest",
        label: t("web.home.widgetOptions.orders.waitingOldest"),
      },
      { value: "space", label: bySpace },
      { value: "kind", label: t("web.home.widgetOptions.orders.waitingKind") },
    ],
    asked: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.askedOldest"),
      },
      {
        value: "person",
        label: t("web.home.widgetOptions.orders.askedPerson"),
      },
      { value: "space", label: bySpace },
    ],
    week: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.weekSoonest"),
      },
      { value: "space", label: bySpace },
    ],
    goals: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.goalsHealth"),
      },
      {
        value: "deadline",
        label: t("web.home.widgetOptions.orders.goalsDeadline"),
      },
    ],
    done: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.doneNewest"),
      },
      { value: "space", label: bySpace },
    ],
    results: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.resultsNewest"),
      },
      {
        value: "review",
        label: t("web.home.widgetOptions.orders.resultsReview"),
      },
      { value: "space", label: bySpace },
    ],
    agents: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.agentsWaiting"),
      },
      { value: "spend", label: t("web.home.widgetOptions.orders.agentsSpend") },
      {
        value: "activity",
        label: t("web.home.widgetOptions.orders.agentsActivity"),
      },
    ],
    live: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.liveRequests"),
      },
      { value: "oldest", label: t("web.home.widgetOptions.orders.liveOldest") },
    ],
    spend: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.spendLatest"),
      },
      {
        value: "largest",
        label: t("web.home.widgetOptions.orders.spendLargest"),
      },
    ],
    changes: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.changesMost"),
      },
      { value: "kind", label: t("web.home.widgetOptions.orders.changesKind") },
    ],
    feed: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.feedNewest"),
      },
      { value: "unseen", label: t("web.home.widgetOptions.orders.feedUnseen") },
    ],
    knowledge: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.knowledgeWaiting"),
      },
      { value: "space", label: bySpace },
      {
        value: "most",
        label: t("web.home.widgetOptions.orders.knowledgeMost"),
      },
    ],
    pinned: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.pinnedOrder"),
      },
      { value: "name", label: t("web.home.widgetOptions.orders.pinnedName") },
    ],
    tools: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.toolsSignIn"),
      },
      { value: "agent", label: t("web.home.widgetOptions.orders.toolsAgent") },
      { value: "tool", label: t("web.home.widgetOptions.orders.toolsTool") },
    ],
    "cant-open": [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.cantOpenCheck"),
      },
      {
        value: "source",
        label: t("web.home.widgetOptions.orders.cantOpenSource"),
      },
      { value: "goal", label: t("web.home.widgetOptions.orders.cantOpenGoal") },
    ],
    storage: [
      {
        value: "default",
        label: t("web.home.widgetOptions.orders.storageParts"),
      },
      { value: "goal", label: t("web.home.widgetOptions.orders.storageGoal") },
    ],
  };
}

const named = (options: readonly string[]) =>
  options.map((label) => ({ value: label, label }));
const key = (options: readonly (readonly [value: string, label: string])[]) =>
  options.map(([value, label]) => ({ value, label }));
const values = (
  options: readonly (string | undefined)[],
  compare: (a: string, b: string) => number,
) =>
  named(
    [...new Set(options.filter((item): item is string => !!item))].sort(
      compare,
    ),
  );
const mapped = (
  options: readonly (string | undefined)[],
  labelOf: (value: string) => string,
  compare: (a: string, b: string) => number,
) =>
  [...new Set(options.filter((item): item is string => !!item))]
    .map((value) => ({ value, label: labelOf(value) }))
    .sort((a, b) => compare(a.label, b.label));

function requestKindLabel(t: Translate, kind: string): string {
  switch (kind) {
    case "Question":
    case "Approval":
    case "Review":
    case "Goal decision":
      return requestKindText(t, kind);
    default:
      return kind;
  }
}

function agentStateLabel(t: Translate, state: string): string {
  switch (state) {
    case "Waiting":
      return t("web.home.widgetOptions.filters.agentWaiting");
    case "Failed":
      return t("web.home.widgetOptions.filters.agentFailed");
    case "Quiet":
      return t("web.home.widgetOptions.filters.agentQuiet");
    case "Working":
      return t("web.home.widgetOptions.filters.agentWorking");
    case "Idle":
      return t("web.home.widgetOptions.filters.agentIdle");
    default:
      return state;
  }
}

function connectionLabel(t: Translate, code: string): string {
  switch (code) {
    case "connected":
    case "live":
      return t("web.home.widgetOptions.filters.connectionConnected");
    case "disconnected":
      return t("web.home.widgetOptions.filters.connectionDisconnected");
    case "needs_sign_in":
    case "expired":
      return t("web.home.widgetOptions.filters.connectionNeedsSignIn");
    case "reads_only":
    case "read-only":
      return t("web.home.widgetOptions.filters.connectionReadsOnly");
    case "unused":
      return t("web.home.widgetOptions.filters.connectionUnused");
    case "waiting_for_ok":
      return t("web.home.widgetOptions.filters.connectionWaitingOk");
    default:
      return code;
  }
}

function feedGroupLabel(t: Translate, group: string): string {
  switch (group) {
    case "Requests":
      return t("web.home.widgetOptions.filters.feedGroupRequests");
    case "Results and tasks":
      return t("web.home.widgetOptions.filters.feedGroupResultsAndTasks");
    case "Goals":
      return t("web.home.widgetOptions.filters.feedGroupGoals");
    case "People and spaces":
      return t("web.home.widgetOptions.filters.feedGroupPeopleAndSpaces");
    case "Security":
      return t("web.home.widgetOptions.filters.feedGroupSecurity");
    default:
      return group;
  }
}

export function widgetOptions(
  t: Translate,
  kind: WidgetKind,
  data: Pick<
    HomePageViewProps,
    "goals" | "agents" | "widgets" | "queue" | "spaces"
  >,
  compare: (a: string, b: string) => number,
  {
    fullList = false,
    agentScope = [],
  }: {
    fullList?: boolean;
    agentScope?: readonly string[];
  } = {},
) {
  const { queue } = data;
  const allowed = (spaceId: string) =>
    data.spaces.some(({ id }) => id === spaceId);
  const goals = data.goals.filter(({ space }) => allowed(space));
  const inAgentScope = (id: string) =>
    allowed(id) && (!agentScope.length || agentScope.includes(id));
  const agents = data.agents.filter((agent) =>
    agentInSpace(agent, inAgentScope, !agentScope.length),
  );
  const widgets = {
    ...data.widgets,
    askedByYou: data.widgets.askedByYou.filter(({ request }) =>
      allowed(request.target.spaceId),
    ),
    live: data.widgets.live.filter(({ spaceId }) => allowed(spaceId)),
    spend: data.widgets.spend.filter(
      ({ space, visible }) => visible && allowed(space),
    ),
    feed: data.widgets.feed.filter(({ space }) => !!space && allowed(space)),
    knowledge: {
      ...data.widgets.knowledge,
      batches: data.widgets.knowledge.batches.filter(
        ({ space, canReview }) => canReview && allowed(space.id),
      ),
    },
    tools: data.widgets.tools.filter(({ spaceIds }) => spaceIds.some(allowed)),
  };
  // An option is offered only where the page holds what it reads.
  const hasGoals = goals.length > 0 || widgets.allGoals.length > 0;
  const hasOutcomes =
    widgets.done.goals.length > 0 || widgets.accepted.length > 0;
  const hasSpend = agents.some(({ spendToday }) => spendToday !== undefined);
  const orders = (orderOptions(t)[kind] ?? []).filter(
    ({ value }) =>
      (kind !== "done" || hasOutcomes) && (value !== "spend" || hasSpend),
  );
  const kindLabel = t("web.home.widgetOptions.filters.kind");
  const agentLabel = t("web.home.widgetOptions.filters.agent");
  const goalLabel = t("web.home.widgetOptions.filters.goal");
  const stateLabel = t("web.home.widgetOptions.filters.state");
  const domains: Partial<Record<WidgetKind, readonly Filter[]>> = {
    waiting: [
      {
        key: "kind",
        label: kindLabel,
        options: mapped(
          queue.requests
            .filter(({ target }) => allowed(target.spaceId))
            .map((item) => item.kind),
          (kind) => requestKindLabel(t, kind),
          compare,
        ),
      },
    ],
    asked: [
      {
        key: "agent",
        label: agentLabel,
        options: values(
          widgets.askedByYou.map(({ request }) => request.asker),
          compare,
        ),
      },
    ],
    week: [
      {
        key: "kind",
        label: kindLabel,
        options: hasGoals
          ? key([
              ["goal", t("web.home.widgetOptions.filters.goals")],
              ["request", t("web.home.widgetOptions.filters.requests")],
            ])
          : [],
      },
    ],
    goals: [
      {
        key: "health",
        label: t("web.home.widgetOptions.filters.health"),
        options: key(
          Object.entries(healthWords(t)).filter(([state]) =>
            goals.some((goal) => goal.state === state),
          ),
        ),
      },
      {
        key: "state",
        label: stateLabel,
        options: key([
          ["active", t("web.home.widgetOptions.filters.active")],
          ["unclaimed", t("web.home.widgetOptions.filters.unclaimed")],
          ["achieved", t("web.home.widgetOptions.filters.achieved")],
        ]),
      },
    ],
    done: [
      {
        key: "kind",
        label: kindLabel,
        options: widgets.done.goals.length
          ? key([
              ["goal", t("web.home.widgetOptions.filters.goals")],
              ["result", t("web.home.widgetOptions.filters.results")],
            ])
          : [],
      },
    ],
    agents: [
      {
        key: "state",
        label: t("web.home.widgetOptions.filters.status"),
        options: mapped(
          agents.map((item) => item.state),
          (state) => agentStateLabel(t, state),
          compare,
        ),
      },
      {
        key: "vendor",
        label: t("web.home.widgetOptions.filters.vendor"),
        options: values(
          agents.map((item) => item.vendor),
          compare,
        ),
      },
      {
        key: "connection",
        label: t("web.home.widgetOptions.filters.connection"),
        options: mapped(
          agents.map((item) => item.connection),
          (code) => connectionLabel(t, code),
          compare,
        ),
      },
    ],
    live: [
      {
        key: "agent",
        label: agentLabel,
        options: values(
          widgets.live.map((item) => item.agent),
          compare,
        ),
      },
      {
        key: "goal",
        label: goalLabel,
        options: values(
          widgets.live.map((item) => item.title),
          compare,
        ),
      },
    ],
    spend: [
      {
        key: "goal",
        label: goalLabel,
        options: values(
          widgets.spend.flatMap((item) => item.goalNames ?? []),
          compare,
        ),
      },
      {
        key: "vendor",
        label: t("web.home.widgetOptions.filters.vendor"),
        options: values(
          widgets.spend.map((item) => item.vendor),
          compare,
        ),
      },
    ],
    changes: [
      {
        key: "kind",
        label: kindLabel,
        options: key([
          ["0", t("web.home.widgetOptions.filters.changeGoalUpdates")],
          ["1", t("web.home.widgetOptions.filters.changeResults")],
          ["2", t("web.home.widgetOptions.filters.changeAnswers")],
          ["3", t("web.home.widgetOptions.filters.changeKnowledge")],
          ["4", t("web.home.widgetOptions.filters.changePeopleAndLiveViews")],
        ]),
      },
    ],
    feed: [
      {
        key: "goal",
        label: goalLabel,
        options: values(
          widgets.feed.map((item) =>
            item.request?.target.section === "goals"
              ? item.request.target.title
              : undefined,
          ),
          compare,
        ),
      },
      {
        key: "agent",
        label: agentLabel,
        options: [
          ...new Map(
            widgets.feed.flatMap((item) => {
              const value = item.byId ?? item.by;
              if (!value || !item.by) return [];
              return [[value, { value, label: item.by }] as const];
            }),
          ).values(),
        ].sort((a, b) => compare(a.label, b.label)),
      },
      {
        key: "kind",
        label: kindLabel,
        options: mapped(
          widgets.feed.map((item) => item.group),
          (group) => feedGroupLabel(t, group),
          compare,
        ),
      },
    ],
    knowledge: [
      {
        key: "reviewer",
        label: t("web.home.widgetOptions.filters.review"),
        options: key([
          ["yours", t("web.home.widgetOptions.filters.waitingOnYou")],
          ["also", t("web.home.widgetOptions.filters.alsoDecide")],
        ]),
      },
      {
        key: "flag",
        label: t("web.home.widgetOptions.filters.flag"),
        options: values(
          widgets.knowledge.batches.map((item) => item.flag),
          compare,
        ),
      },
    ],
    pinned: [
      {
        key: "kind",
        label: kindLabel,
        options: key([
          ["goal", t("web.home.widgetOptions.filters.goals")],
          ["entry", t("web.home.widgetOptions.filters.knowledgeEntries")],
          ["live-view", t("web.home.widgetOptions.filters.liveViews")],
        ]),
      },
    ],
    tools: [
      {
        key: "agent",
        label: agentLabel,
        options: values(
          widgets.tools.flatMap((item) =>
            signInAgents(item).map(({ name }) => name),
          ),
          compare,
        ),
      },
      {
        key: "state",
        label: stateLabel,
        options: key(
          toolStates
            .filter((state) =>
              widgets.tools.some(({ status }) => status.state === state),
            )
            .map((state) => [state, toolStateLabel(t, state)] as const),
        ),
      },
    ],
  };
  return {
    orders: kind === "changes" && !fullList ? [] : orders,
    filters: (domains[kind] ?? []).filter(({ options }) => options.length),
  };
}
