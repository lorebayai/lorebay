import type { RegistryAgentActivity } from "@lorebay/ui/agent-registry";
import { matchesFoldedText, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { AgentStatusTone } from "@lorebay/ui/at-work-now";
import type { AgentStatusTask } from "../my-agents/model";

const registryStatuses = {
  waiting_on_you: { label: "Waiting on you", tone: "waiting" },
  failed: { label: "Failed", tone: "failed" },
  quiet: { label: "Quiet", tone: "neutral" },
  waiting_on: { label: "Waiting", tone: "neutral" },
  blocked: { label: "Blocked by a task", tone: "neutral" },
  working: { label: "Working", tone: "working" },
  idle: { label: "Idle", tone: "neutral" },
} as const satisfies Record<string, { label: string; tone: AgentStatusTone }>;

export type RegistryAgentStatusKey = keyof typeof registryStatuses;
type AgentStatus = RegistryAgentStatusKey;

export type RegistryDisconnectActor =
  | { kind: "you" | "admin" | "product" | "unknown" }
  | { kind: "person"; name: string };

export type RegistryDisconnection = {
  by: string | null;
  actor: RegistryDisconnectActor;
  at: string;
};

/** Fields read from each agent in the authorized registry. */
export type RegistryAgentRecord = {
  id: string;
  name: string;
  vendor: { code?: string | null; name: string };
  sponsor: { id: string; name: string };
  spaces: readonly { id: string; name: string }[];
  private_spaces: number;
  work?: string;
  tone?: "tint-1" | "tint-2" | "tint-3";
  status: AgentStatus;
  connection?: string;
  last_task_at: string | null;
  last_used_at?: string | null;
  sign_ins: readonly { last_used_at: string | null }[];
  disconnected: RegistryDisconnection | null;
};

export type RegistryStatusDetail = {
  who?: string;
  since?: string | number;
  blockingTask?: AgentStatusTask;
};
export type RegistryFilters = Partial<
  Record<"sponsor" | "vendor" | "space" | "status" | "connection", string>
>;
export type RegistryTarget = { id: string; sponsorId: string };
export type RegistryDisconnectPreview = {
  access?: readonly string[];
  /** What stops for each agent; an agent left out has no open work. */
  agents: readonly { id: string; stops: readonly string[] }[];
  stays?: readonly string[];
  stopPrompt?: string;
};
export type RegistryDisconnectResult = { id: string } & (
  | { disconnected: RegistryDisconnection }
  /** The server's own words for refusing this agent. */
  | { refusal: string }
);

export type RegistryAvailability = "ready" | "loading" | "failed" | "stale";

/** The display data for an approval in the registry's resolved requests. */
export type RegistryPastRequest = {
  id: string;
  kind: string;
  state: string;
  title: string;
  decision: string;
  spaceId?: string;
  href?: string;
};

export function agentRegistryStatusLabel(status: AgentStatus) {
  return status === "waiting_on"
    ? "Waiting on another person"
    : registryStatuses[status].label;
}

export function registryStatusTone(status: AgentStatus) {
  return registryStatuses[status].tone;
}

function registryVendor({ vendor }: RegistryAgentRecord) {
  return vendor.code || vendor.name;
}

export function registryConnection(record: RegistryAgentRecord) {
  return record.disconnected
    ? "disconnected"
    : (record.connection ?? "connected");
}

export const registryStatusOrder = [
  "waiting_on_you",
  "failed",
  "quiet",
  "waiting_on",
  "blocked",
  "working",
  "idle",
] as const;

export const registryConnectionLabels = {
  connected: "Connected",
  needs_sign_in: "Needs sign-in",
  waiting_for_ok: "Waiting for OK",
  unused: "Unused",
  reads_only: "Reads only",
  disconnected: "Disconnected",
} as const;

export type RegistryChoices = Record<
  keyof RegistryFilters,
  readonly { value: string; label: string; count?: number }[]
>;

export function registryChoices(
  agents: readonly RegistryAgentRecord[],
  compare: (a: string, b: string) => number,
  t?: Translate,
): RegistryChoices {
  const unique = (entries: readonly (readonly [string, string])[]) =>
    Array.from(new Map(entries), ([value, label]) => ({
      value,
      label,
      count: entries.filter(([entry]) => entry === value).length,
    })).sort((a, b) => compare(a.label, b.label));
  const statuses = new Set(
    agents.filter((agent) => !agent.disconnected).map(({ status }) => status),
  );
  const connections = new Set(agents.map(registryConnection));
  return {
    sponsor: unique(agents.map(({ sponsor }) => [sponsor.id, sponsor.name])),
    vendor: unique(
      agents.map((agent) => [registryVendor(agent), agent.vendor.name]),
    ),
    space: unique(
      agents.flatMap(({ spaces }) =>
        spaces.map(({ id, name }) => [id, name] as const),
      ),
    ),
    status: registryStatusOrder
      .filter((state) => statuses.has(state))
      .map((state) => ({
        value: state,
        label: t
          ? t("web.agents.registry.statusLabel", { status: state })
          : registryStatuses[state].label,
        count: agents.filter(
          (agent) => !agent.disconnected && agent.status === state,
        ).length,
      })),
    connection: Object.entries(registryConnectionLabels)
      .filter(([value]) => connections.has(value))
      .map(([value, label]) => ({
        value,
        label: t
          ? t("web.agents.registry.connectionLabel", { connection: value })
          : label,
        count: agents.filter((agent) => registryConnection(agent) === value)
          .length,
      })),
  };
}

export function matchingRegistryAgents(
  agents: readonly RegistryAgentRecord[],
  search: string,
  filters: RegistryFilters,
) {
  return agents.filter(
    (agent) =>
      matchesFoldedText(agent.name, search) &&
      (!filters.sponsor || agent.sponsor.id === filters.sponsor) &&
      (!filters.vendor || registryVendor(agent) === filters.vendor) &&
      (!filters.space || agent.spaces.some(({ id }) => id === filters.space)) &&
      (!filters.status ||
        (!agent.disconnected && agent.status === filters.status)) &&
      (!filters.connection || registryConnection(agent) === filters.connection),
  );
}

const minute = 60_000;

export function registryDate(at: string, format: Formats) {
  const stamp = Date.parse(at);
  return Number.isFinite(stamp)
    ? format.monthDay(stamp).replace(" ", "\u00a0")
    : "";
}

export function registryAgeMinutes(
  at: string | null,
  asOf: number,
): number | undefined {
  if (!at) return undefined;
  const elapsed = Math.max(0, Math.floor((asOf - Date.parse(at)) / minute));
  if (!Number.isFinite(elapsed)) return undefined;
  return elapsed < 1 ? 0 : elapsed;
}

function latestUse(agent: RegistryAgentRecord) {
  return [
    agent.last_used_at,
    ...agent.sign_ins.map(({ last_used_at }) => last_used_at),
  ].reduce<string | null>(
    (current, last_used_at) =>
      last_used_at &&
      Number.isFinite(Date.parse(last_used_at)) &&
      (!current || Date.parse(last_used_at) > Date.parse(current))
        ? last_used_at
        : current,
    null,
  );
}

export function withRegistryDisconnection(
  agent: RegistryAgentRecord,
  receipt: RegistryDisconnection | undefined,
) {
  if (!receipt || agent.disconnected) return agent;
  const latest = latestUse(agent);
  return latest && Date.parse(latest) > Date.parse(receipt.at)
    ? agent
    : { ...agent, disconnected: receipt };
}

export function registryLastSeenInfo(
  agent: RegistryAgentRecord,
  asOf: number,
): RegistryAgentActivity["seen"] | undefined {
  const latest = latestUse(agent);
  if (!latest) return undefined;
  if (agent.disconnected) return { day: latest };
  const minutes = registryAgeMinutes(latest, asOf);
  if (minutes === undefined) return undefined;
  if (minutes >= 1440 && minutes < 2880) return { yesterday: true };
  return { minutes };
}
