import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import { z } from "zod";

import {
  agentConnection,
  agentSort,
  agentStatus,
  agentVendorCode,
  agentVendors,
  listAgents,
  type AgentConnectionCode,
  type AgentCounts,
  type AgentSortCode,
  type AgentStatusCode,
  type AgentVendorCode,
  type ListedAgent,
} from "../../api/agents";
import { basedRouteHref } from "../../shell/route-navigation";
import type {
  AgentOrder,
  AgentRecord,
  AgentSpace,
  AgentStatus,
} from "../../views/agents/my-agents/model";

export type AgentsSearch = Record<
  string,
  string | readonly string[] | undefined
>;

export type AgentMemberSpace = {
  id: string;
  slug: string;
  name: string;
  role: "owner" | "admin" | "contributor" | "viewer";
};

export type AgentsQuery = {
  status: readonly AgentStatusCode[];
  connection: readonly AgentConnectionCode[];
  vendor: readonly AgentVendorCode[];
  space: readonly string[];
  q: string;
  sort: AgentSortCode;
};

export const agentPageFactsSchema = z.object({
  taskTitles: z.record(z.string(), z.string()),
  waitingQuestions: z.record(z.string(), z.string()),
  actorNames: z.record(z.string(), z.string()),
});

export type AgentPageFacts = z.output<typeof agentPageFactsSchema>;

/** Builds the lookup key for a task title inside {@link AgentPageFacts.taskTitles}. */
export function taskTitleKey(spaceId: string, key: string): string {
  return `${spaceId}:${key}`;
}

/** Creates an empty {@link AgentPageFacts} bundle. */
export function emptyAgentPageFacts(): AgentPageFacts {
  return {
    taskTitles: {},
    waitingQuestions: {},
    actorNames: {},
  };
}

/** Merges newly loaded page facts into previously loaded facts. */
export function mergeAgentPageFacts(
  current: AgentPageFacts,
  next: AgentPageFacts,
): AgentPageFacts {
  return {
    taskTitles: { ...current.taskTitles, ...next.taskTitles },
    waitingQuestions: { ...current.waitingQuestions, ...next.waitingQuestions },
    actorNames: { ...current.actorNames, ...next.actorNames },
  };
}

const minuteMs = 60_000;
const hourMs = 60 * minuteMs;
const dayMs = 24 * hourMs;
const tones = ["tint-1", "tint-2", "tint-3"] as const;

function words(value: string | readonly string[] | undefined): string[] {
  const entries: readonly string[] =
    typeof value === "string" ? [value] : (value ?? []);
  return entries
    .flatMap((entry) => entry.split(","))
    .map((entry) => entry.trim())
    .filter(Boolean);
}

function unique<T extends string>(values: readonly T[]): T[] {
  return [...new Set(values)];
}

function toneFor(id: string): (typeof tones)[number] {
  let hash = 0;
  for (let index = 0; index < id.length; index++) {
    hash = (hash * 31 + id.charCodeAt(index)) >>> 0;
  }
  return tones[hash % tones.length] ?? "tint-1";
}

function parseIsoMs(iso: string | null | undefined): number | undefined {
  if (!iso) return undefined;
  const ms = Date.parse(iso);
  return Number.isFinite(ms) ? ms : undefined;
}

function shortAge(iso: string, nowMs: number, timeZone: string): string {
  const atMs = parseIsoMs(iso);
  if (atMs === undefined) return "";
  const diffMs = Math.max(0, nowMs - atMs);
  if (diffMs < minuteMs) return "just now";
  if (diffMs < hourMs) return `${String(Math.floor(diffMs / minuteMs))} min`;
  if (diffMs < dayMs) return `${String(Math.floor(diffMs / hourMs))} h`;
  const days = Math.floor(diffMs / dayMs);
  if (days < 7) return `${String(days)} d`;
  return new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    timeZone,
  }).format(new Date(atMs));
}

function sentenceAge(iso: string, nowMs: number, timeZone: string): string {
  const label = shortAge(iso, nowMs, timeZone);
  if (!label) return "";
  if (label === "just now") return label;
  const atMs = parseIsoMs(iso);
  if (atMs !== undefined && nowMs - atMs < 7 * dayMs) {
    return `${label} ago`;
  }
  return label;
}

function harnessFor(item: ListedAgent): string {
  const software = item.sign_ins[0]?.tool.software_id?.trim();
  if (software) return software;
  return item.vendor.code?.trim() || item.vendor.name;
}

function statusDisplay(
  item: ListedAgent,
  nowMs: number,
  timeZone: string,
): { status: AgentStatus; statusLabel: string } {
  switch (item.status) {
    case "waiting_on_you":
      return { status: "Waiting on you", statusLabel: "Waiting on you" };
    case "quiet":
      return { status: "Quiet", statusLabel: "Quiet" };
    case "waiting_on":
      return {
        status: "Waiting on another person",
        statusLabel: item.waiting_on_name
          ? `Waiting on ${item.waiting_on_name}`
          : "Waiting on another person",
      };
    case "working":
      return { status: "Working", statusLabel: "Working" };
    case "idle": {
      if (
        item.awaiting_first_space ||
        (item.spaces.length === 0 && item.private_spaces === 0)
      ) {
        return { status: "Idle", statusLabel: "Idle\u00a0· no space yet" };
      }
      const age = item.last_task_at
        ? shortAge(item.last_task_at, nowMs, timeZone)
        : "";
      return {
        status: "Idle",
        statusLabel: age ? `Idle\u00a0· ${age}` : "Idle",
      };
    }
  }
}

function connectionDisplay(
  item: ListedAgent,
  nowMs: number,
  timeZone: string,
): { connection: AgentRecord["connection"]; connectionLabel: string } {
  switch (item.connection) {
    case "needs_sign_in":
      return { connection: "expired", connectionLabel: "Needs sign-in" };
    case "reads_only":
      return { connection: "read-only", connectionLabel: "Reads only" };
    case "unused":
      return { connection: "live", connectionLabel: "Unused" };
    case "waiting_for_ok":
      return { connection: "live", connectionLabel: "Waiting for OK" };
    case "disconnected":
      return { connection: "live", connectionLabel: "Disconnected" };
    case "connected": {
      const age = item.last_used_at
        ? shortAge(item.last_used_at, nowMs, timeZone)
        : "";
      return {
        connection: "live",
        connectionLabel: age ? `Connected\u00a0· ${age}` : "Connected",
      };
    }
  }
}

function resolvedTaskTitle(
  item: ListedAgent,
  facts?: AgentPageFacts,
): string | undefined {
  if (!item.current_task) return undefined;
  return (
    facts?.taskTitles[
      taskTitleKey(item.current_task.space.id, item.current_task.key)
    ] ?? item.current_task.key
  );
}

function lineDisplay(
  item: ListedAgent,
  nowMs: number,
  timeZone: string,
  facts?: AgentPageFacts,
): string {
  if (
    item.disconnected === null &&
    (item.status === "waiting_on_you" || item.status === "waiting_on")
  ) {
    const question = facts?.waitingQuestions[item.id];
    if (question) return question;
  }
  if (item.current_task) {
    const title = resolvedTaskTitle(item, facts) ?? item.current_task.key;
    return `${title} in ${item.current_task.space.name}`;
  }
  if (item.awaiting_first_space) return "Waiting for its first space";
  if (item.last_task_at) {
    const ago = sentenceAge(item.last_task_at, nowMs, timeZone);
    return ago ? `Last task ${ago}` : "Idle";
  }
  if (item.last_used_at) {
    const ago = sentenceAge(item.last_used_at, nowMs, timeZone);
    return ago ? `Last seen ${ago}` : "No tasks yet";
  }
  return "No tasks yet";
}

/** Whitelists `/agents` URL parameters against server enums and caller member spaces. */
export function agentsQuery(
  search: AgentsSearch,
  memberSpaces: readonly Pick<AgentMemberSpace, "id" | "slug">[],
): AgentsQuery {
  const spaceLookup = new Map<string, string>();
  for (const space of memberSpaces) {
    spaceLookup.set(space.slug, space.slug);
    spaceLookup.set(space.id, space.slug);
  }
  const status = unique(
    words(search.status).flatMap((value) => {
      const parsed = agentStatus.safeParse(value);
      return parsed.success ? [parsed.data] : [];
    }),
  );
  const connection = unique(
    words(search.connection).flatMap((value) => {
      const parsed = agentConnection.safeParse(value);
      return parsed.success ? [parsed.data] : [];
    }),
  );
  const vendor = unique(
    words(search.vendor).flatMap((value) => {
      const parsed = agentVendorCode.safeParse(value);
      return parsed.success ? [parsed.data] : [];
    }),
  );
  const space = unique(
    words(search.space).flatMap((value) => {
      const matched = spaceLookup.get(value);
      return matched ? [matched] : [];
    }),
  );
  const qRaw = typeof search.q === "string" ? search.q : search.q?.[0];
  const sortRaw =
    typeof search.sort === "string" ? search.sort : search.sort?.[0];
  const sortParsed = agentSort.safeParse(sortRaw);
  return {
    status,
    connection,
    vendor,
    space,
    q: typeof qRaw === "string" ? qRaw : "",
    sort: sortParsed.success ? sortParsed.data : "attention",
  };
}

/** Serializes `/agents` address parameters, keeping `namespace` when specified. */
export function toSearch(
  query: AgentsQuery,
  preservedNamespace?: string,
): URLSearchParams {
  const params = new URLSearchParams();
  if (preservedNamespace) params.set("namespace", preservedNamespace);
  for (const status of query.status) params.append("status", status);
  for (const connection of query.connection)
    params.append("connection", connection);
  for (const vendor of query.vendor) params.append("vendor", vendor);
  for (const space of query.space) params.append("space", space);
  if (query.q.trim()) params.set("q", query.q.trim());
  if (query.sort !== "attention") params.set("sort", query.sort);
  return params;
}

/** Builds the `listAgents` API request object from sanitized URL state. */
export function apiInput(
  namespace: string,
  query: AgentsQuery,
  cursor?: string,
) {
  const q = query.q.trim();
  return {
    namespace,
    all: false,
    ...(query.status.length ? { status: [...query.status] } : {}),
    ...(query.connection.length ? { connection: [...query.connection] } : {}),
    ...(query.vendor.length ? { vendor: [...query.vendor] } : {}),
    ...(query.space.length ? { space: [...query.space] } : {}),
    ...(q ? { q } : {}),
    sort: query.sort,
    limit: 100,
    ...(cursor ? { cursor } : {}),
  } satisfies z.input<typeof listAgents.input>;
}

/** Converts a server `ListedAgent` into the UI `AgentRecord` shape and optional history line. */
export function agentRow(
  item: ListedAgent,
  options: {
    nowMs: number;
    timeZone: string;
    viewerId?: string;
    namespaceSlug: string;
    webBase: string;
    facts?: AgentPageFacts;
  },
): { record: AgentRecord; historyLine?: string } {
  const { nowMs, timeZone, viewerId, namespaceSlug, webBase, facts } = options;
  const { status, statusLabel } = statusDisplay(item, nowMs, timeZone);
  const { connection, connectionLabel } = connectionDisplay(
    item,
    nowMs,
    timeZone,
  );
  const spaces: AgentSpace[] = item.spaces.map((space) => ({
    id: space.id,
    name: space.name,
    href: basedRouteHref(webBase, "space", {
      namespace: namespaceSlug,
      space: space.slug,
    }),
    role: space.role === "viewer" ? "Viewer" : "Contributor",
  }));

  const record: AgentRecord = {
    id: item.id,
    name: item.name,
    harness: harnessFor(item),
    vendor: item.vendor.name,
    tone: toneFor(item.id),
    namespace: namespaceSlug,
    spaces,
    privateSpaces: item.private_spaces,
    connection,
    connectionLabel: item.disconnected ? undefined : connectionLabel,
    status,
    statusLabel,
    line: lineDisplay(item, nowMs, timeZone, facts),
    task: item.current_task
      ? {
          key: item.current_task.key,
          title: resolvedTaskTitle(item, facts) ?? item.current_task.key,
          spaceId: item.current_task.space.id,
          href: basedRouteHref(webBase, "task", {
            namespace: namespaceSlug,
            space: item.current_task.space.slug,
            key: item.current_task.key,
          }),
        }
      : undefined,
    signsIn: item.sign_ins.map((signIn) => ({
      id: signIn.id,
      tool: signIn.tool.name,
      used: signIn.last_used_at
        ? sentenceAge(signIn.last_used_at, nowMs, timeZone)
        : "never used",
    })),
    refusal: item.refusal ?? undefined,
  };

  if (!item.disconnected) return { record };

  const actorName = item.disconnected.actor
    ? facts?.actorNames[item.disconnected.actor]
    : undefined;
  const who =
    viewerId && item.disconnected.actor === viewerId
      ? "by you"
      : actorName
        ? `by ${actorName}`
        : item.disconnected.reason;
  const when = sentenceAge(item.disconnected.at, nowMs, timeZone);
  return {
    record,
    historyLine: when ? `${who}\u00a0· ${when}` : who,
  };
}

/** Converts URL parameters into UI `FilterSelections`. */
export function uiFilters(query: AgentsQuery): FilterSelections {
  return {
    ...(query.status.length ? { status: [...query.status] } : {}),
    ...(query.space.length ? { space: [...query.space] } : {}),
    ...(query.vendor.length ? { tool: [...query.vendor] } : {}),
    ...(query.connection.length ? { connection: [...query.connection] } : {}),
  };
}

/** Maps UI filter selections back onto server-accepted `AgentsQuery` filter arrays. */
export function queryFromUiFilters(
  next: FilterSelections,
  sort: AgentOrder,
  q: string,
  memberSpaces: readonly Pick<AgentMemberSpace, "id" | "slug">[],
): AgentsQuery {
  return agentsQuery(
    {
      status: next.status ?? [],
      connection: next.connection ?? [],
      vendor: next.tool ?? [],
      space: next.space ?? [],
      q,
      sort,
    },
    memberSpaces,
  );
}

/** Builds server-backed `FilterBar` fields from first-page live counts and caller spaces. */
export function agentFilters(
  counts: AgentCounts | undefined,
  spaces: readonly AgentMemberSpace[],
  query: AgentsQuery,
): FilterField[] {
  const statusCounts = counts?.status;
  const vendorCounts = counts?.vendor ?? {};
  const toolOptions = agentVendors
    .filter(
      ({ code }) =>
        (vendorCounts[code] ?? 0) > 0 || query.vendor.includes(code),
    )
    .map(({ code, name }) => ({
      value: code,
      label: name,
      count: vendorCounts[code],
    }));
  return [
    {
      id: "status",
      label: "Status",
      options: [
        {
          value: "waiting_on_you",
          label: "Waiting on you",
          count: statusCounts?.waiting_on_you,
        },
        {
          value: "quiet",
          label: "Quiet",
          count: statusCounts?.quiet,
        },
        {
          value: "waiting_on",
          label: "Waiting on someone",
          count: statusCounts?.waiting_on,
        },
        {
          value: "working",
          label: "Working",
          count: statusCounts?.working,
        },
        {
          value: "idle",
          label: "Idle",
          count: statusCounts?.idle,
        },
      ],
    },
    {
      id: "space",
      label: "Space",
      options: spaces.map(({ slug, name }) => ({ value: slug, label: name })),
    },
    {
      id: "tool",
      label: "Tool",
      options: toolOptions,
    },
    {
      id: "connection",
      label: "Connection",
      options: [
        { value: "connected", label: "Connected" },
        { value: "needs_sign_in", label: "Needs sign-in" },
        { value: "waiting_for_ok", label: "Waiting for OK" },
        { value: "unused", label: "Unused" },
        { value: "reads_only", label: "Reads only" },
        { value: "disconnected", label: "Disconnected" },
      ],
    },
  ];
}

export function sampleAgentsRow(spaceName?: string): AgentRecord {
  return {
    id: "sample-agent",
    name: "Your agent",
    harness: "claude-code",
    vendor: "Claude Code",
    tone: "tint-2",
    status: "Working",
    statusLabel: "Working",
    line: "Checking the launch links",
    connection: "live",
    connectionLabel: "Connected",
    spaces: spaceName
      ? [{ id: "sample-space", name: spaceName, role: "Contributor" }]
      : [],
    signsIn: [],
  };
}
