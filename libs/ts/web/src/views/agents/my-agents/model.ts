import { matchesFoldedText } from "@lorebay/ui/format";
import type { AgentActivity, AgentIdentity } from "@lorebay/ui/at-work-now";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import type { TrackRecordProps } from "@lorebay/ui/track-record";
import type { Outcome, Request } from "../../spaces/requests/request";
import type { PluginTool } from "../join-prompt/join-view";

export const groups = [
  { key: "Waiting on you", statuses: ["Waiting on you"] },
  { key: "Failed or quiet", statuses: ["Failed", "Quiet"] },
  {
    key: "Working",
    statuses: ["Waiting on another person", "Blocked by a task", "Working"],
  },
  { key: "Idle", statuses: ["Idle"] },
] as const;

export type AgentStatus = (typeof groups)[number]["statuses"][number];
export type AgentSpaceRoleCode = "owner" | "admin" | "contributor" | "viewer";
export type AgentSpace = {
  id: string;
  name: string;
  href?: string;
  role: string;
  roleCode?: AgentSpaceRoleCode;
};
type AgentTask = {
  recordId?: string;
  title: string;
  key: string;
  href?: string;
  spaceId: string;
  spaceName?: string;
};

export type AgentFinishedTaskItem = {
  id: string;
  key: string;
  title: string;
  spaceId: string;
  spaceName: string;
  href?: string;
  endedAt: string;
};

export type AgentStatusTask = {
  id: string;
  key: string;
  href?: string;
  spaceId: string;
};

export interface AgentSignIn {
  id: string;
  tool: string;
  reportedName?: string;
  used: string;
  sharedWith?: readonly string[];
  personalContext?: boolean;
}

export interface AgentRecord extends AgentIdentity {
  id: string;
  vendor: string;
  sponsor?: string;
  spaces: readonly AgentSpace[];
  privateSpaces?: number;
  namespace?: string;
  connection: "live" | "expired" | "read-only";
  connectionLabel?: string;
  statusLabel?: string;
  blockingTask?: AgentStatusTask;
  failedTask?: AgentStatusTask & {
    title?: string;
    reason?: string;
    /** Only set when the timestamp surely belongs to the failed task. */
    failedAt?: string;
  };
  lastSeen?: string;
  task?: AgentTask;
  finishedTasks?: readonly AgentFinishedTaskItem[];
  awaitingFirstSpace?: boolean;
  status: AgentStatus;
  line: string;
  outcome?: string;
  signsIn: readonly AgentSignIn[];
  /** Present while a connected Claude Code or Codex hasn’t run the plugin. */
  pluginRequest?: string;
  pluginTool?: PluginTool;
  disconnectedTools?: readonly (AgentSignIn & { disconnected: string })[];
  activity?: AgentActivity;
  trackRecord?: Omit<
    Extract<TrackRecordProps, { variant?: "cells" }>,
    "variant"
  >;
  spendToday?: string;
  spendNote?: string;
  usage?: {
    verified: boolean;
    joined: string;
  };
  request?: Request;
  decisionTint?: 1 | 2 | 3;
  bringBack?: () => void;
  /** The sentence of a server's own limit that refuses the agent. */
  refusal?: string;
}

export interface AgentActions {
  stopPrompt?: string;
  followUpPrompt?: string;
  renamePrompt?: string;
  addSpace?: () => void;
  reconnect?: () => void;
  disconnect?: () => void;
  relayedHref?: string;
  spaceRemovals?: Readonly<Record<string, (() => void) | undefined>>;
  toolDisconnects?: Readonly<Record<string, (() => void) | undefined>>;
}

export type AgentDecision = { outcome: Outcome; undo?: () => void };

export type AgentOrder = "attention" | "name";

export function groupFor(status: AgentStatus) {
  return groups.find(({ statuses }) =>
    (statuses as readonly AgentStatus[]).includes(status),
  );
}

export function sortAgents(
  records: readonly AgentRecord[],
  order: AgentOrder,
  compare: (a: string, b: string) => number,
) {
  return [...records].sort((first, second) => {
    if (order === "attention") {
      const rank =
        groups.findIndex((item) => item === groupFor(first.status)) -
        groups.findIndex((item) => item === groupFor(second.status));
      if (rank) return rank;
    }
    return compare(first.name, second.name);
  });
}

export function connectionFor(record: AgentRecord) {
  return record.connection;
}

export function agentToolFilterValue({
  harness,
  vendor,
}: Pick<AgentRecord, "harness" | "vendor">) {
  return harness?.trim() || `vendor:${vendor}`;
}

export function matchingAgents(
  records: readonly AgentRecord[],
  selections: FilterSelections,
  search: string,
) {
  const includes = (key: string, value: string) =>
    !selections[key]?.length || selections[key].includes(value);
  return records.filter(
    (record) =>
      matchesFoldedText(record.name, search) &&
      includes("status", groupFor(record.status)?.key ?? "") &&
      (record.spaces.length
        ? record.spaces.some(({ id }) => includes("space", id))
        : includes("space", "unassigned")) &&
      includes("tool", agentToolFilterValue(record)) &&
      includes("connection", connectionFor(record)),
  );
}
