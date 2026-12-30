import type { Translate } from "@lorebay/ui/messages";
import type { ConnectedToolsProps } from "@lorebay/ui/connected-tools";
import type { Request } from "../../spaces/requests/request";
import type { HomeAgent, HomeChange, HomeGoal, HomeSpace } from "./model";
import type { Preferences } from "./widget-options";

function dueOrder(due?: string) {
  const time = due && Date.parse(due);
  return typeof time === "number" && Number.isFinite(time)
    ? time
    : Number.MAX_VALUE;
}

export function matchesGoal(goal: HomeGoal, { filters }: Preferences) {
  if (filters.health && goal.state !== filters.health) return false;
  switch (filters.state) {
    case "active":
      return goal.state !== "achieved" && goal.state !== "dropped";
    case "unclaimed":
      return !goal.agent;
    case "achieved":
      return goal.state === "achieved";
    default:
      return true;
  }
}

export function agentInSpace(
  agent: HomeAgent,
  matches: (spaceId: string) => boolean,
  includeUnjoined = false,
) {
  return (
    (includeUnjoined && agent.space === "") ||
    (agent.spaceIds ?? [agent.space]).some(matches)
  );
}

export function matchesAgent(agent: HomeAgent, { filters }: Preferences) {
  return (
    (!filters.state || agent.state === filters.state) &&
    (!filters.vendor || agent.vendor === filters.vendor) &&
    (!filters.connection || agent.connection === filters.connection)
  );
}

export function orderRequests(
  requests: readonly Request[],
  { order, filters }: Preferences,
  spaces: readonly HomeSpace[],
  compare: (a: string, b: string) => number,
) {
  const name = (spaceId: string) =>
    spaces.find(({ id }) => id === spaceId)?.name ?? spaceId;
  return requests
    .filter(({ kind }) => !filters.kind || kind === filters.kind)
    .sort((a, b) => {
      switch (order) {
        case "oldest":
          return b.minutes - a.minutes;
        case "space":
          return compare(name(a.target.spaceId), name(b.target.spaceId));
        case "kind":
          return compare(a.kind, b.kind);
        default:
          return 0;
      }
    });
}

export function filterChanges<T extends HomeChange>(
  changes: readonly T[],
  { order, filters }: Preferences,
  fullList = false,
) {
  const total = ({ parts }: HomeChange) =>
    parts.reduce((sum, part) => sum + part, 0);
  const firstKind = ({ parts }: HomeChange) =>
    parts.findIndex((part) => part > 0);
  return changes
    .map((change) => ({
      ...change,
      parts: filters.kind
        ? change.parts.map((part, index) =>
            index === Number(filters.kind) ? part : 0,
          )
        : change.parts,
    }))
    .filter((change) => total(change) > 0)
    .sort(
      (a, b) =>
        (fullList && order === "kind" ? firstKind(a) - firstKind(b) : 0) ||
        total(b) - total(a),
    );
}

const goalOrder = [
  "off",
  "blocked",
  "missing",
  "risk",
  "on",
  "noagent",
  "proposed",
  "achieved",
];
const agentOrder = ["Failed", "Waiting", "Quiet", "Working", "Idle"];

export function compareGoals(a: HomeGoal, b: HomeGoal, order: string) {
  return (
    (order === "deadline" ? dueOrder(a.due) - dueOrder(b.due) : 0) ||
    goalOrder.indexOf(a.state) - goalOrder.indexOf(b.state)
  );
}

export function compareAgents(a: HomeAgent, b: HomeAgent, order: string) {
  const failedDiff =
    Number(b.state === "Failed") - Number(a.state === "Failed");
  return (
    failedDiff ||
    (order === "spend"
      ? (b.spendToday ?? 0) - (a.spendToday ?? 0)
      : order === "activity"
        ? (b.recentActivity ?? 0) - (a.recentActivity ?? 0)
        : 0) ||
    agentOrder.indexOf(a.state) - agentOrder.indexOf(b.state)
  );
}

type SignIn = ConnectedToolsProps["records"][number];

export type HomeTool = SignIn & {
  /** The other agents that sign in with the same tool connection. */
  alsoUsedBy?: readonly SignIn["agent"][];
};

export function signInAgents({ agent, alsoUsedBy = [] }: HomeTool) {
  return [agent, ...alsoUsedBy];
}

// Listed in the order "Needs sign-in first" sorts them.
export const toolStates: readonly SignIn["status"]["state"][] = [
  "needs-sign-in",
  "waiting-ok",
  "unused",
  "disconnected",
  "live",
];

export function toolStateLabel(
  t: Translate,
  state: SignIn["status"]["state"],
): string {
  switch (state) {
    case "needs-sign-in":
      return t("web.home.widgetOrder.toolStates.needsSignIn");
    case "waiting-ok":
      return t("web.home.widgetOrder.toolStates.waitingOk");
    case "unused":
      return t("web.home.widgetOrder.toolStates.unused");
    case "disconnected":
      return t("web.home.widgetOrder.toolStates.disconnected");
    case "live":
      return t("web.home.widgetOrder.toolStates.live");
  }
}
