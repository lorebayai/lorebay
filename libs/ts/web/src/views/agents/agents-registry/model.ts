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

/** Fields read from each agent in the authorized registry. */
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
  /** What stops for each agent; an agent left out has no open work. */
  agents: readonly { id: string; stops: readonly string[] }[];
  stays?: readonly string[];
  stopPrompt: string;
};
export type RegistryDisconnectResult = { id: string } & (
  | { disconnected: RegistryDisconnection }
  /** The server's own words for refusing this agent. */
  | { refusal: string }
);

export type RegistryAvailability = "ready" | "loading" | "failed" | "stale";

export type RegistryCount = { label: string; count: number };
/** Counts of the registry's live agents, before search and filters. */
export type RegistryCounts = {
  sponsors?: number;
  vendors?: readonly RegistryCount[];
  statuses?: readonly RegistryCount[];
  /** Agents disconnected in the last 30 days, which the total leaves out. */
  disconnected?: number;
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

const statusOrder = [
  "waiting_on_you",
  "failed",
  "quiet",
  "working",
  "waiting_on",
  "blocked",
  "idle",
] as const;

function tally(labels: readonly string[]) {
  const counts = new Map<string, number>();
  for (const label of labels) counts.set(label, (counts.get(label) ?? 0) + 1);
  return Array.from(counts, ([label, count]) => ({ label, count }));
}

export function registryCounts(
  agents: readonly RegistryAgentRecord[],
  details: Readonly<Record<string, RegistryStatusDetail>> = {},
): RegistryCounts {
  const live = agents.filter(({ disconnected }) => !disconnected);
  return {
    sponsors: new Set(live.map(({ sponsor }) => sponsor.id)).size,
    vendors: tally(live.map(({ vendor }) => vendor.name)),
    statuses: tally(
      statusOrder.flatMap((status) =>
        live
          .filter((agent) => agent.status === status)
          .map(({ id }) => {
            const who = details[id]?.who?.trim().split(/\s+/u)[0];
            return status === "waiting_on" && who
              ? `Waiting on ${who}`
              : statusLabels[status].label;
          }),
      ),
    ),
    disconnected: agents.length - live.length,
  };
}

export type RegistryChoices = Record<
  keyof RegistryFilters,
  readonly { value: string; label: string }[]
>;

export function registryChoices(
  agents: readonly RegistryAgentRecord[],
): RegistryChoices {
  const unique = (entries: readonly (readonly [string, string])[]) =>
    Array.from(new Map(entries), ([value, label]) => ({ value, label })).sort(
      (a, b) => a.label.localeCompare(b.label),
    );
  const statuses = new Set(agents.map(registryStatus));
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
    status: [
      ...statusOrder
        .filter((state) => statuses.has(state))
        .map((state) => ({
          value: state,
          label: statusLabels[state].label,
        })),
      ...(statuses.has("disconnected")
        ? [{ value: "disconnected", label: "Disconnected" }]
        : []),
    ],
  };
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

const shortDate = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const minute = 60_000;

export function registryDate(at: string) {
  const stamp = Date.parse(at);
  return Number.isFinite(stamp)
    ? shortDate.format(stamp).replace(" ", "\u00a0")
    : "";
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
