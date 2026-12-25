import type { Translate } from "@lorebay/ui/messages";
import type { WidgetKind } from "./catalog";
import type { HomePageViewProps } from "./home-page-view";
import { changeKinds, healthWords } from "./model";
import {
  agentInSpace,
  signInAgents,
  toolStates,
  toolStateWords,
} from "./widget-order";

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

const orderOptions: Partial<Record<WidgetKind, readonly Option[]>> = {
  waiting: [
    { value: "default", label: "Blocking first" },
    { value: "oldest", label: "Oldest waiting" },
    { value: "space", label: "By space" },
    { value: "kind", label: "By kind" },
  ],
  asked: [
    { value: "default", label: "Oldest first" },
    { value: "person", label: "By person" },
    { value: "space", label: "By space" },
  ],
  week: [
    { value: "default", label: "Soonest" },
    { value: "space", label: "By space" },
  ],
  goals: [
    { value: "default", label: "Worst health first" },
    { value: "deadline", label: "Nearest deadline" },
  ],
  done: [
    { value: "default", label: "Newest" },
    { value: "space", label: "By space" },
  ],
  results: [
    { value: "default", label: "Newest delivered" },
    { value: "review", label: "For me first" },
    { value: "space", label: "By space" },
  ],
  agents: [
    { value: "default", label: "Waiting first" },
    { value: "spend", label: "Spend today" },
    { value: "activity", label: "Recent activity" },
  ],
  live: [
    { value: "default", label: "Requests first" },
    { value: "oldest", label: "Started earliest" },
  ],
  spend: [
    { value: "default", label: "Latest report" },
    { value: "largest", label: "Largest figure" },
  ],
  changes: [
    { value: "default", label: "Most change" },
    { value: "kind", label: "By kind of change" },
  ],
  feed: [
    { value: "default", label: "Newest activity first" },
    { value: "unseen", label: "Unseen first" },
  ],
  knowledge: [
    { value: "default", label: "Waiting on you first" },
    { value: "space", label: "By space" },
    { value: "most", label: "Most proposals" },
  ],
  pinned: [
    { value: "default", label: "Pin order" },
    { value: "name", label: "A–Z" },
  ],
  tools: [
    { value: "default", label: "Needs sign-in first" },
    { value: "agent", label: "By agent" },
    { value: "tool", label: "By tool" },
  ],
  "cant-open": [
    { value: "default", label: "Backing a check first" },
    { value: "source", label: "By source" },
    { value: "goal", label: "By goal" },
  ],
  storage: [
    { value: "default", label: "Storage parts" },
    { value: "goal", label: "Split by goal" },
  ],
};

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

export function widgetOptions(
  t: Translate,
  kind: WidgetKind,
  data: Pick<
    HomePageViewProps,
    "goals" | "agents" | "widgets" | "queue" | "spaces"
  >,
  compare: (a: string, b: string) => number,
  fullList = false,
) {
  const { queue } = data;
  const allowed = (spaceId: string) =>
    data.spaces.some(({ id }) => id === spaceId);
  const goals = data.goals.filter(({ space }) => allowed(space));
  const agents = data.agents.filter((agent) => agentInSpace(agent, allowed));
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
  const orders = (orderOptions[kind] ?? []).filter(
    ({ value }) =>
      (kind !== "done" || hasOutcomes) && (value !== "spend" || hasSpend),
  );
  const domains: Partial<Record<WidgetKind, readonly Filter[]>> = {
    waiting: [
      {
        key: "kind",
        label: "Kind",
        options: values(
          queue.requests
            .filter(({ target }) => allowed(target.spaceId))
            .map((item) => item.kind),
          compare,
        ),
      },
    ],
    asked: [
      {
        key: "agent",
        label: "Agent",
        options: values(
          widgets.askedByYou.map(({ request }) => request.asker),
          compare,
        ),
      },
    ],
    week: [
      {
        key: "kind",
        label: "Kind",
        options: hasGoals
          ? key([
              ["goal", "Goals"],
              ["request", "Requests"],
            ])
          : [],
      },
    ],
    goals: [
      {
        key: "health",
        label: "Health",
        options: key(
          Object.entries(healthWords(t)).filter(([state]) =>
            goals.some((goal) => goal.state === state),
          ),
        ),
      },
      {
        key: "state",
        label: "State",
        options: key([
          ["active", "Active"],
          ["unclaimed", "Unclaimed"],
          ["achieved", "Achieved"],
        ]),
      },
    ],
    done: [
      {
        key: "kind",
        label: "Kind",
        options: widgets.done.goals.length
          ? key([
              ["goal", "Goals"],
              ["result", "Results"],
            ])
          : [],
      },
    ],
    agents: [
      {
        key: "state",
        label: "Status",
        options: values(
          agents.map((item) => item.state),
          compare,
        ),
      },
      {
        key: "vendor",
        label: "Vendor",
        options: values(
          agents.map((item) => item.vendor),
          compare,
        ),
      },
      {
        key: "connection",
        label: "Connection",
        options: values(
          agents.map((item) => item.connection),
          compare,
        ),
      },
    ],
    live: [
      {
        key: "agent",
        label: "Agent",
        options: values(
          widgets.live.map((item) => item.agent),
          compare,
        ),
      },
      {
        key: "goal",
        label: "Goal",
        options: values(
          widgets.live.map((item) => item.title),
          compare,
        ),
      },
    ],
    spend: [
      {
        key: "goal",
        label: "Goal",
        options: values(
          widgets.spend.flatMap((item) => item.goalNames ?? []),
          compare,
        ),
      },
      {
        key: "vendor",
        label: "Vendor",
        options: values(
          widgets.spend.map((item) => item.vendor),
          compare,
        ),
      },
    ],
    changes: [
      {
        key: "kind",
        label: "Kind",
        options: changeKinds(t).map((kind, index) => ({
          value: String(index),
          label: kind.charAt(0).toUpperCase() + kind.slice(1),
        })),
      },
    ],
    feed: [
      {
        key: "goal",
        label: "Goal",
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
        label: "Agent",
        options: values(
          widgets.feed.map((item) => item.by),
          compare,
        ),
      },
      {
        key: "kind",
        label: "Kind",
        options: values(
          widgets.feed.map((item) => item.group),
          compare,
        ),
      },
    ],
    knowledge: [
      {
        key: "reviewer",
        label: "Review",
        options: key([
          ["yours", "Waiting on you"],
          ["also", "You can also decide"],
        ]),
      },
      {
        key: "flag",
        label: "Flag",
        options: values(
          widgets.knowledge.batches.map((item) => item.flag),
          compare,
        ),
      },
    ],
    pinned: [
      {
        key: "kind",
        label: "Kind",
        options: key([
          ["goal", "Goals"],
          ["entry", "Knowledge entries"],
          ["live-view", "Live views"],
        ]),
      },
    ],
    tools: [
      {
        key: "agent",
        label: "Agent",
        options: values(
          widgets.tools.flatMap((item) =>
            signInAgents(item).map(({ name }) => name),
          ),
          compare,
        ),
      },
      {
        key: "state",
        label: "State",
        options: key(
          toolStates
            .filter((state) =>
              widgets.tools.some(({ status }) => status.state === state),
            )
            .map((state) => [state, toolStateWords[state]] as const),
        ),
      },
    ],
  };
  return {
    orders: kind === "changes" && !fullList ? [] : orders,
    filters: (domains[kind] ?? []).filter(({ options }) => options.length),
  };
}
