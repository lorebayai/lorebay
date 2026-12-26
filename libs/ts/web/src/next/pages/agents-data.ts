import type { Translate } from "@lorebay/ui/messages";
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
  type AgentDetail,
  type AgentSignIn,
  type AgentSortCode,
  type AgentStatusCode,
  type AgentVendorCode,
  type ListedAgent,
  type ResolvedAgentRequest,
} from "../../api/agents";
import type { Person } from "../../api/people";
import { requestDetail } from "../../api/requests";
import { basedRouteHref } from "../../shell/route-navigation";
import { spaceOnlyTarget } from "../../views/spaces/requests/request";
import type { PluginTool } from "../../views/agents/join-prompt/join-view";
import type { AgentViewRecord } from "../../views/agents/my-agents/agent-detail";
import type {
  AgentOrder,
  AgentRecord,
  AgentSpace,
  AgentStatus,
} from "../../views/agents/my-agents/model";
import {
  registryAge,
  registryConnectionLabels,
  registryStatusOrder,
  type RegistryAgentRecord,
  type RegistryChoices,
  type RegistryCounts,
  type RegistryDisconnection,
  type RegistryPastRequest,
} from "../../views/agents/agents-registry/model";
import { operationVerb } from "./inbox-projection";
import { oneOf, type Search } from "./query-values";

export type AgentsSearch = Record<
  string,
  string | readonly string[] | undefined
>;

export type AgentMemberSpace = {
  id: string;
  slug: string;
  name: string;
  role: "owner" | "admin" | "contributor" | "viewer";
  joined_at?: string | null;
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
  waitingRequests: z.record(z.string(), requestDetail),
  actorNames: z.record(z.string(), z.string()),
});

export type AgentPageFacts = z.output<typeof agentPageFactsSchema>;

export function taskTitleKey(spaceId: string, key: string): string {
  return `${spaceId}:${key}`;
}

export function emptyAgentPageFacts(): AgentPageFacts {
  return {
    taskTitles: {},
    waitingQuestions: {},
    waitingRequests: {},
    actorNames: {},
  };
}

export function mergeAgentPageFacts(
  current: AgentPageFacts,
  next: AgentPageFacts,
): AgentPageFacts {
  return {
    taskTitles: { ...current.taskTitles, ...next.taskTitles },
    waitingQuestions: { ...current.waitingQuestions, ...next.waitingQuestions },
    waitingRequests: { ...current.waitingRequests, ...next.waitingRequests },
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
    case "failed":
      return { status: "Failed", statusLabel: "Failed" };
    case "quiet": {
      const age = item.last_write_at
        ? registryAge(item.last_write_at, nowMs)
        : undefined;
      return {
        status: "Quiet",
        statusLabel: age && age !== "now" ? `Quiet for ${age}` : "Quiet",
      };
    }
    case "waiting_on":
      return {
        status: "Waiting on another person",
        statusLabel: item.waiting_on_name
          ? `Waiting on ${item.waiting_on_name}`
          : "Waiting on another person",
      };
    case "blocked":
      return {
        status: "Blocked by a task",
        statusLabel: item.status_task
          ? `Blocked by ${item.status_task.key}`
          : "Blocked by a task",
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

function connectionDisplay(item: ListedAgent): {
  connection: AgentRecord["connection"];
  connectionLabel?: string;
} {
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
      return { connection: "live" };
    case "connected":
      return { connection: "live", connectionLabel: "Connected" };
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
  return "No tasks yet";
}

function disconnectActorSummary(
  ending: NonNullable<ListedAgent["disconnected"]>,
  viewerId: string | undefined,
  facts: AgentPageFacts | undefined,
  peopleById?: ReadonlyMap<string, Pick<Person, "id" | "name">>,
): { by: string | null; label: string } {
  const actorName = ending.actor
    ? (facts?.actorNames[ending.actor] ??
      peopleById?.get(ending.actor)?.name.trim())
    : undefined;
  switch (ending.reason) {
    case "removed":
      return { by: null, label: "sponsor removed" };
    case "left":
      return { by: null, label: "sponsor left" };
    case "account_deleted":
      return { by: null, label: "sponsor account deleted" };
    case "disconnected":
      if (viewerId && ending.actor === viewerId)
        return { by: viewerId, label: "by you" };
      if (actorName) return { by: ending.actor, label: `by ${actorName}` };
      return {
        by: ending.actor,
        label: ending.actor ? "by an admin" : "by Lorebay",
      };
    default:
      return {
        by: ending.actor,
        label: actorName ? `by ${actorName}` : "disconnected",
      };
  }
}

function disconnectSummary(
  ending: NonNullable<ListedAgent["disconnected"]>,
  viewerId: string | undefined,
  facts: AgentPageFacts | undefined,
): string {
  return disconnectActorSummary(ending, viewerId, facts).label;
}

export function registryDisconnection(
  ending: NonNullable<ListedAgent["disconnected"]>,
  viewerId: string | undefined,
  facts: AgentPageFacts | undefined,
  peopleById?: ReadonlyMap<string, Pick<Person, "id" | "name">>,
): RegistryDisconnection {
  if (
    ending.reason === "left" ||
    ending.reason === "removed" ||
    ending.reason === "account_deleted"
  ) {
    return {
      by: null,
      reason: "disconnected by Lorebay",
      at: ending.at,
    };
  }
  const { by, label } = disconnectActorSummary(
    ending,
    viewerId,
    facts,
    peopleById,
  );
  return {
    by,
    reason: label.startsWith("by ") ? `disconnected ${label}` : label,
    at: ending.at,
  };
}

export type RegistryQuery = {
  sponsor?: string;
  status?: AgentStatusCode;
  connection?: AgentConnectionCode;
  vendor?: AgentVendorCode;
  space?: string;
  q: string;
};

const registryStatusLabels: Record<AgentStatusCode, string> = {
  waiting_on_you: "Waiting on you",
  failed: "Failed",
  quiet: "Quiet",
  waiting_on: "Waiting",
  blocked: "Blocked by a task",
  working: "Working",
  idle: "Idle",
};

export function registryQuery(
  search: Search,
  options: {
    sponsorIds: readonly string[];
    memberSpaces: readonly Pick<AgentMemberSpace, "id" | "slug">[];
  },
): RegistryQuery {
  const spaceLookup = new Map<string, string>();
  for (const space of options.memberSpaces) {
    spaceLookup.set(space.slug, space.slug);
    spaceLookup.set(space.id, space.slug);
  }
  const spaceRaw = typeof search.space === "string" ? search.space : undefined;
  const qRaw = typeof search.q === "string" ? search.q : search.q?.[0];
  return {
    sponsor: oneOf(search.sponsor, options.sponsorIds),
    status: oneOf(search.status, agentStatus.options),
    connection: oneOf(search.connection, agentConnection.options),
    vendor: oneOf(search.vendor, agentVendorCode.options),
    space: spaceRaw ? spaceLookup.get(spaceRaw) : undefined,
    q: typeof qRaw === "string" ? qRaw.replaceAll("\0", "") : "",
  };
}

export function toRegistrySearch(
  query: RegistryQuery,
  preservedNamespace?: string,
): URLSearchParams {
  const params = new URLSearchParams();
  if (preservedNamespace) params.set("namespace", preservedNamespace);
  if (query.sponsor) params.set("sponsor", query.sponsor);
  if (query.status) params.set("status", query.status);
  if (query.connection) params.set("connection", query.connection);
  if (query.vendor) params.set("vendor", query.vendor);
  if (query.space) params.set("space", query.space);
  if (query.q.trim()) params.set("q", query.q);
  return params;
}

export function isRegistryQueryNarrowed(query: RegistryQuery): boolean {
  return Boolean(
    query.sponsor ||
    query.status ||
    query.connection ||
    query.vendor ||
    query.space ||
    query.q.trim(),
  );
}

export function registryApiInput(
  namespace: string,
  query: RegistryQuery,
  cursor?: string,
  resolvedRequestsCursor?: string,
  limit = 100,
) {
  const q = query.q.trim();
  return {
    namespace,
    all: true,
    ...(query.sponsor ? { sponsor: query.sponsor } : {}),
    ...(query.status ? { status: [query.status] } : {}),
    ...(query.connection ? { connection: [query.connection] } : {}),
    ...(query.vendor ? { vendor: [query.vendor] } : {}),
    ...(query.space ? { space: [query.space] } : {}),
    ...(q ? { q } : {}),
    limit,
    ...(cursor ? { cursor } : {}),
    ...(resolvedRequestsCursor
      ? { resolved_requests_cursor: resolvedRequestsCursor }
      : {}),
  } satisfies z.input<typeof listAgents.input>;
}

export function registryRow(
  item: ListedAgent,
  options: {
    viewerId?: string;
    facts?: AgentPageFacts;
    peopleById: ReadonlyMap<string, Pick<Person, "id" | "name">>;
  },
): RegistryAgentRecord {
  const { viewerId, facts, peopleById } = options;
  const sponsorName =
    peopleById.get(item.sponsor)?.name.trim() ||
    item.sponsor_name?.trim() ||
    "Former member";
  return {
    id: item.id,
    name: item.name,
    vendor: {
      code: harnessFor(item),
      name: item.vendor.name,
    },
    sponsor: { id: item.sponsor, name: sponsorName },
    spaces: item.spaces.map(({ id, name }) => ({ id, name })),
    private_spaces: item.private_spaces,
    status: item.status,
    connection: item.disconnected ? "disconnected" : item.connection,
    last_task_at: item.last_task_at,
    last_used_at: item.last_used_at ?? null,
    sign_ins: item.sign_ins.map(({ last_used_at }) => ({ last_used_at })),
    disconnected: item.disconnected
      ? registryDisconnection(item.disconnected, viewerId, facts, peopleById)
      : null,
  };
}

export function registryCountsFromPage(
  counts?: AgentCounts,
  disconnected?: number,
): RegistryCounts {
  if (!counts) return disconnected !== undefined ? { disconnected } : {};
  const sponsors = counts.sponsor ? Object.keys(counts.sponsor).length : 0;
  const knownVendors = new Map<string, string>(
    agentVendors.map(({ code, name }) => [code, name]),
  );
  const vendors = [
    ...agentVendors.flatMap(({ code, name }) => {
      const count = counts.vendor[code] ?? 0;
      return count > 0 ? [{ label: name, count }] : [];
    }),
    ...Object.entries(counts.vendor).flatMap(([code, count]) =>
      count > 0 && !knownVendors.has(code) ? [{ label: code, count }] : [],
    ),
  ];
  const statuses = registryStatusOrder.flatMap((state) => {
    const count = counts.status[state];
    return count > 0 ? [{ label: registryStatusLabels[state], count }] : [];
  });
  return {
    sponsors,
    vendors,
    statuses,
    ...(disconnected !== undefined ? { disconnected } : {}),
  };
}

export function registryPageChoices({
  counts,
  items,
  knownSponsors,
  knownVendors,
  peopleById,
  spaces,
  query,
  compare,
}: {
  counts?: AgentCounts;
  items: readonly ListedAgent[];
  knownSponsors?: ReadonlyMap<string, string>;
  knownVendors?: ReadonlySet<string>;
  peopleById: ReadonlyMap<string, Pick<Person, "id" | "name">>;
  spaces: readonly Pick<AgentMemberSpace, "id" | "slug" | "name">[];
  query: RegistryQuery;
  compare: (a: string, b: string) => number;
}): RegistryChoices {
  const sponsorMap = new Map<string, string>();
  const addSponsor = (id: string, fallbackName?: string) => {
    if (!id || sponsorMap.has(id)) return;
    const label =
      peopleById.get(id)?.name.trim() ||
      knownSponsors?.get(id)?.trim() ||
      fallbackName?.trim();
    if (label) sponsorMap.set(id, label);
  };
  if (knownSponsors) {
    for (const [id, name] of knownSponsors) addSponsor(id, name);
  }
  if (counts?.sponsor) {
    for (const id of Object.keys(counts.sponsor)) addSponsor(id);
  }
  for (const item of items) addSponsor(item.sponsor, item.sponsor_name);
  if (query.sponsor) addSponsor(query.sponsor);

  const vendorCodes = new Set<string>(knownVendors ?? []);
  for (const item of items) {
    if (item.vendor.code) vendorCodes.add(item.vendor.code);
  }
  const vendorMap = new Map<string, string>();
  for (const { code, name } of agentVendors) {
    if (
      (counts?.vendor[code] ?? 0) > 0 ||
      vendorCodes.has(code) ||
      query.vendor === code
    ) {
      vendorMap.set(code, name);
    }
  }

  return {
    sponsor: Array.from(sponsorMap, ([value, label]) => ({
      value,
      label,
    })).sort((a, b) => compare(a.label, b.label)),
    vendor: Array.from(vendorMap, ([value, label]) => ({
      value,
      label,
    })).sort((a, b) => compare(a.label, b.label)),
    space: [...spaces]
      .map(({ slug, name }) => ({ value: slug, label: name }))
      .sort((a, b) => compare(a.label, b.label)),
    status: registryStatusOrder
      .filter(
        (state) => (counts?.status[state] ?? 0) > 0 || query.status === state,
      )
      .map((state) => ({
        value: state,
        label: registryStatusLabels[state],
      })),
    connection: Object.entries(registryConnectionLabels).map(
      ([value, label]) => ({ value, label }),
    ),
  };
}

const resolvedRequestStates = new Set(["approved", "rejected", "resolved"]);

export function pastRequest(
  t: Translate,
  item: ResolvedAgentRequest,
): RegistryPastRequest {
  const { resolution } = item;
  const verb =
    operationVerb(resolution.decision) ??
    (resolution.outcome.trim() || "Resolved");
  const title =
    item.target?.title ??
    spaceOnlyTarget(t, item.space?.id ?? "", item.asker.name, "Approval").title;
  return {
    id: item.id,
    kind: item.kind,
    state: resolvedRequestStates.has(item.state) ? "resolved" : item.state,
    title,
    decision: resolution.by?.name ? `${verb} by ${resolution.by.name}` : verb,
    ...(item.space ? { spaceId: item.space.id } : {}),
    ...(item.short_link ? { href: item.short_link } : {}),
  };
}

// Invalid parameters are dropped so list_agents never answers validation.failed.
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
    q: typeof qRaw === "string" ? qRaw.replaceAll("\0", "") : "",
    sort: sortParsed.success ? sortParsed.data : "attention",
  };
}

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
  const { connection, connectionLabel } = connectionDisplay(item);
  const spaces: AgentSpace[] = item.spaces.map((space) => ({
    id: space.id,
    name: space.name,
    href: basedRouteHref(webBase, "space", {
      namespace: namespaceSlug,
      space: space.slug,
    }),
    role: space.role === "viewer" ? "Viewer" : "Contributor",
  }));

  const pluginSignIn = item.sign_ins.find((signIn) => signIn.plugin_request);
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
      personalContext: signIn.receives_personal_context,
    })),
    pluginRequest: pluginSignIn?.plugin_request,
    pluginTool: pluginSignIn ? pluginToolForSignIn(pluginSignIn) : undefined,
    refusal: item.refusal ?? undefined,
  };

  if (!item.disconnected) return { record };

  const who = disconnectSummary(item.disconnected, viewerId, facts);
  const when = sentenceAge(item.disconnected.at, nowMs, timeZone);
  return {
    record,
    historyLine: when ? `${who}\u00a0· ${when}` : who,
  };
}

export function uiFilters(query: AgentsQuery): FilterSelections {
  return {
    ...(query.status.length ? { status: [...query.status] } : {}),
    ...(query.space.length ? { space: [...query.space] } : {}),
    ...(query.vendor.length ? { tool: [...query.vendor] } : {}),
    ...(query.connection.length ? { connection: [...query.connection] } : {}),
  };
}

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
          value: "failed",
          label: "Failed",
          count: statusCounts?.failed,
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
          value: "blocked",
          label: "Blocked by a task",
          count: statusCounts?.blocked,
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

const waitingKinds: Readonly<Record<string, string>> = {
  question: "Question",
  approval: "Approval",
  proposal: "Knowledge proposal",
  result: "Task result",
  goal_confirmation: "Goal confirmation",
  membership: "Space membership",
  join: "Space join",
};

function formatWaitingKind(kind: string): string {
  if (waitingKinds[kind]) return waitingKinds[kind];
  const spaced = kind.replaceAll("_", " ").trim();
  return spaced ? spaced.charAt(0).toUpperCase() + spaced.slice(1) : "Request";
}

function formatJoinedDate(
  iso: string,
  nowMs: number,
  timeZone: string,
): string {
  const atMs = parseIsoMs(iso);
  if (atMs === undefined) return "—";
  const formatYear = new Intl.DateTimeFormat("en-US", {
    year: "numeric",
    timeZone,
  });
  const sameYear =
    formatYear.format(new Date(atMs)) === formatYear.format(new Date(nowMs));
  return new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    ...(sameYear ? {} : { year: "numeric" }),
    timeZone,
  }).format(new Date(atMs));
}

function initialsOf(name: string): string {
  const parts = name.trim().split(/\s+/u).filter(Boolean);
  const first = parts[0];
  if (!first) return "?";
  const last = parts[parts.length - 1];
  if (parts.length === 1 || !last)
    return Array.from(first)[0]?.toUpperCase() ?? "?";
  return (
    (Array.from(first)[0] ?? "") + (Array.from(last)[0] ?? "")
  ).toUpperCase();
}

function formatNameList(names: readonly string[]): string {
  const first = names[0] ?? "";
  const second = names[1] ?? "";
  const last = names[names.length - 1] ?? "";
  if (names.length <= 1) return first;
  if (names.length === 2) return `${first} and ${second}`;
  return `${names.slice(0, -1).join(", ")}, and ${last}`;
}

function signInPostsLine(signIn: AgentSignIn, sponsor: string | null): string {
  const owner = sponsor ?? "you";
  const where = signIn.posts
    ? "Posts in a shared team channel"
    : `Posts only to ${owner}`;
  const source =
    signIn.posts_set_by === "tool"
      ? " · set by tool"
      : signIn.posts_set_by === "person"
        ? ` · set by ${owner}`
        : "";
  return `${where}${source}`;
}

function pluginToolForSignIn(signIn: AgentSignIn): PluginTool {
  const code = signIn.tool.software_id;
  if (code === "codex" || code === "claude-code") return code;
  const base = signIn.tool.name
    .trim()
    .replace(/\s*\([^()]*\)\s*$/u, "")
    .toLowerCase();
  return base === "codex" ? "codex" : "claude-code";
}

function harnessForSignIn(
  signIn: AgentSignIn,
  fallback: string | undefined,
): string {
  return (
    signIn.tool.software_id?.trim() ||
    signIn.vendor.code?.trim() ||
    signIn.vendor.name.trim() ||
    fallback ||
    ""
  );
}

/** Builds a base `AgentViewRecord` and sponsor flag from a `GET /v1/namespaces/{ns}/agents/{agent}` payload. */
export function agentDetail(
  detail: AgentDetail,
  options: {
    nowMs: number;
    timeZone: string | null;
    viewerId: string;
    namespaceSlug: string;
    webBase: string;
    facts?: AgentPageFacts;
  },
): { record: AgentViewRecord; isSponsor: boolean } {
  const { nowMs, viewerId, facts } = options;
  const timeZone = options.timeZone ?? "UTC";
  const isSponsor = detail.sponsor === viewerId;
  const { record: baseRow } = agentRow(detail, { ...options, timeZone });
  const disconnected = detail.disconnected !== null;
  const joined = formatJoinedDate(detail.joined_at, nowMs, timeZone);

  const identity: AgentRecord = {
    ...baseRow,
    usage: {
      verified: detail.vendor.strength === "verified",
      joined,
    },
  };

  const liveSignIns = detail.sign_ins.filter(
    (s) => s.state !== "disconnected" && s.ending == null,
  );
  const endedSignIns = detail.sign_ins
    .filter((s) => s.state === "disconnected" || s.ending != null)
    .sort(
      (a, b) =>
        (parseIsoMs(b.ending?.at ?? b.created_at) ?? 0) -
        (parseIsoMs(a.ending?.at ?? a.created_at) ?? 0),
    );

  const disconnectedWho = detail.disconnected
    ? disconnectSummary(detail.disconnected, viewerId, facts)
    : undefined;
  const disconnectedWhen = detail.disconnected
    ? sentenceAge(detail.disconnected.at, nowMs, timeZone)
    : undefined;
  const disconnectedNote = detail.disconnected
    ? `Disconnected ${disconnectedWho ?? ""}${disconnectedWhen ? ` · ${disconnectedWhen}` : ""}`
    : undefined;

  const waitingEntries = detail.waiting.map((entry) => ({
    id: entry.id,
    key: entry.key,
    kind: formatWaitingKind(entry.kind),
    shortLink: entry.short_link ?? undefined,
  }));

  const sponsor = detail.sponsor_name?.trim()
    ? {
        name: detail.sponsor_name.trim(),
        initial: initialsOf(detail.sponsor_name),
      }
    : undefined;

  const signIns: AgentViewRecord["signIns"] = liveSignIns.map((signIn) => {
    const used = signIn.last_used_at
      ? `used ${sentenceAge(signIn.last_used_at, nowMs, timeZone)}`
      : "never used";
    const posts = signInPostsLine(
      signIn,
      isSponsor ? null : detail.sponsor_name?.trim() || "its sponsor",
    );
    const sharedWith = signIn.agents
      .filter(
        (carried) => carried.id !== detail.id && carried.ended_at === null,
      )
      .map((carried) => carried.name);
    const sharedList = formatNameList(sharedWith);
    return {
      id: signIn.id,
      name: signIn.tool.name,
      harness: harnessForSignIn(signIn, identity.harness),
      summary: used,
      detail: posts,
      personalContext: signIn.receives_personal_context,
      pluginRequest: signIn.plugin_request,
      pluginTool: signIn.plugin_request
        ? pluginToolForSignIn(signIn)
        : undefined,
      unverified: signIn.vendor.strength !== "verified",
      strength: signIn.vendor.strength,
      ...(sharedWith.length > 0
        ? {
            shared: {
              label: `shared with ${sharedList}`,
              description: `${detail.name} and ${sharedList} share this connected tool. Telling them apart is a label, not a boundary.`,
            },
          }
        : {}),
    };
  });

  const signInHistory = endedSignIns.map((signIn) => {
    const who = signIn.ending
      ? disconnectSummary(signIn.ending, viewerId, facts)
      : "disconnected";
    const when = signIn.ending
      ? sentenceAge(signIn.ending.at, nowMs, timeZone)
      : "";
    const used = signIn.last_used_at
      ? `last used ${sentenceAge(signIn.last_used_at, nowMs, timeZone)}`
      : "never used";
    return {
      id: signIn.id,
      name: signIn.tool.name,
      detail: [who, when, used].filter(Boolean).join(" · "),
    };
  });

  const record: AgentViewRecord = {
    identity,
    workWord: disconnected
      ? "Disconnected"
      : (baseRow.statusLabel ?? baseRow.status),
    ...(waitingEntries.length ? { waitingEntries } : {}),
    disconnected,
    disconnectedNote,
    sponsor,
    vendorStrength: detail.vendor.strength ?? undefined,
    spaces: baseRow.spaces.map((space) => ({
      id: space.id,
      name: space.name,
      role: space.role,
      href: space.href,
    })),
    ...(detail.private_spaces > 0
      ? { privateSpacesCount: detail.private_spaces }
      : {}),
    spaceCount: String(detail.spaces.length + detail.private_spaces),
    signIns,
    signInCount: String(liveSignIns.length),
    ...(signInHistory.length ? { signInHistory } : {}),
  };

  return { record, isSponsor };
}

/** The space the join control presets: the writable space joined last, else the first member space. */
export function defaultJoinSpace(
  memberSpaces: readonly AgentMemberSpace[],
  connectSpaceId?: AgentsSearch["connect"],
): AgentMemberSpace | undefined {
  const writable = memberSpaces.filter(({ role }) => role !== "viewer");
  // The API writes every time in one UTC form, so the text sorts by time.
  const [joinedLast] = writable.toSorted((one, other) =>
    (other.joined_at ?? "").localeCompare(one.joined_at ?? ""),
  );
  return (
    (connectSpaceId
      ? writable.find(({ id }) => id === connectSpaceId)
      : undefined) ??
    joinedLast ??
    memberSpaces[0]
  );
}
