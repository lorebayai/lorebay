import type { StatusLabelValue } from "@lorebay/ui/status-label";

const statusLabels = {
  waiting_on_you: {
    object: "agent",
    state: "waiting-you",
    label: "Waiting on you",
  },
  failed: { object: "agent", state: "failed", label: "Failed" },
  quiet: { object: "agent", state: "quiet", label: "Quiet" },
  waiting_on: { object: "agent", state: "waiting", label: "Waiting" },
  blocked: { object: "agent", state: "blocked", label: "Blocked" },
  working: { object: "agent", state: "working", label: "Working" },
  idle: { object: "agent", state: "idle", label: "Idle" },
} as const satisfies Record<string, StatusLabelValue & { label: string }>;

type AgentStatus = keyof typeof statusLabels;

export type RegistryDisconnection = {
  by: string | null;
  reason: string;
  at: string;
};

/** Fields read from each agent in the complete registry result. */
export type RegistryAgentRecord = {
  id: string;
  name: string;
  vendor: { code?: string | null; name: string };
  sponsor: { id: string; name: string };
  spaces: readonly { id: string; name: string }[];
  private_spaces: number;
  status: AgentStatus;
  last_task_at: string | null;
  sign_ins: readonly { last_used_at: string | null }[];
  disconnected: RegistryDisconnection | null;
};

export type RegistryStatusDetail = { who?: string; since?: string };
export type RegistryFilters = Partial<
  Record<"sponsor" | "vendor" | "space" | "status", string>
>;
export type RegistryTarget = { id: string; sponsorId: string };
export type RegistryDisconnectPreview = {
  access?: readonly string[];
  stops: readonly string[];
  stays?: readonly string[];
  stopPrompt: string;
};
export type RegistryDisconnectResult = {
  id: string;
  disconnected: RegistryDisconnection;
};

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

export function agentRegistryStatus(status: AgentStatus) {
  return statusLabels[status];
}

export function registryVendor({ vendor }: RegistryAgentRecord) {
  return vendor.code ? `code:${vendor.code}` : `name:${vendor.name}`;
}

export function registryStatus(record: RegistryAgentRecord) {
  return record.disconnected ? "disconnected" : record.status;
}

export function matchingRegistryAgents(
  agents: readonly RegistryAgentRecord[],
  search: string,
  filters: RegistryFilters,
) {
  const query = search.trim().toLocaleLowerCase();
  return agents.filter(
    (agent) =>
      agent.name.toLocaleLowerCase().includes(query) &&
      (!filters.sponsor || agent.sponsor.id === filters.sponsor) &&
      (!filters.vendor || registryVendor(agent) === filters.vendor) &&
      (!filters.space || agent.spaces.some(({ id }) => id === filters.space)) &&
      (!filters.status || registryStatus(agent) === filters.status),
  );
}

const names = new Intl.ListFormat("en", { type: "conjunction" });

export function registryNames(
  agents: readonly Pick<RegistryAgentRecord, "name">[],
) {
  return names.format(agents.map(({ name }) => name));
}

export function registrySpaces({
  spaces,
  private_spaces,
}: RegistryAgentRecord) {
  const visible = spaces.map(({ name }) => name).join(" · ");
  return private_spaces
    ? [visible, `+${String(private_spaces)} private`].filter(Boolean).join(", ")
    : visible;
}

const shortDate = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const minute = 60_000;

export function registryDate(at: string) {
  const stamp = Date.parse(at);
  return Number.isFinite(stamp) ? shortDate.format(stamp) : "";
}

export function registryAge(at: string | null, asOf: number) {
  if (!at) return undefined;
  const elapsed = Math.max(0, Math.floor((asOf - Date.parse(at)) / minute));
  if (!Number.isFinite(elapsed)) return undefined;
  if (elapsed < 1) return "now";
  if (elapsed < 60) return `${String(elapsed)} min`;
  if (elapsed < 1440) return `${String(Math.floor(elapsed / 60))} h`;
  return `${String(Math.floor(elapsed / 1440))} d`;
}

function latestUse(agent: RegistryAgentRecord) {
  return agent.sign_ins.reduce<string | null>(
    (current, { last_used_at }) =>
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

export function registryLastSeen(agent: RegistryAgentRecord, asOf: number) {
  const latest = latestUse(agent);
  if (!latest) return undefined;
  if (agent.disconnected) return registryDate(latest);
  const age = registryAge(latest, asOf);
  if (age === "now") return age;
  if (age === "1 d") return "yesterday";
  return age && `${age} ago`;
}
