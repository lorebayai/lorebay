import type { Formats } from "@lorebay/ui/format";
import { resolveHarness } from "@lorebay/ui/harness-logo";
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
import { oauthToolLabel } from "../../shell/oauth-tool-words";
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
  registryAgeMinutes,
  registryConnectionLabels,
  registryStatusOrder,
  type RegistryAgentRecord,
  type RegistryChoices,
  type RegistryCounts,
  type RegistryDisconnectActor,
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
  sortExplicit?: boolean;
};

export const agentPageFactsSchema = z.object({
  taskTitles: z.record(z.string(), z.string()),
  failedTasks: z.record(
    z.string(),
    z.object({ title: z.string(), reason: z.string().optional() }),
  ),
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
    failedTasks: {},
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
    failedTasks: { ...current.failedTasks, ...next.failedTasks },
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

export function toneFor(id: string): (typeof tones)[number] {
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

function shortAge(
  iso: string,
  nowMs: number,
  format: Formats,
  t: Translate,
): { justNow: boolean; withinWeek: boolean; label: string } | undefined {
  const atMs = parseIsoMs(iso);
  if (atMs === undefined) return undefined;
  const diffMs = Math.max(0, nowMs - atMs);
  if (diffMs < minuteMs) {
    return {
      justNow: true,
      withinWeek: true,
      label: t("web.agents.myAgents.justNow"),
    };
  }
  const minutes = Math.floor(diffMs / minuteMs);
  if (diffMs < 7 * dayMs) {
    return {
      justNow: false,
      withinWeek: true,
      label: format.age(minutes),
    };
  }
  return {
    justNow: false,
    withinWeek: false,
    label: format.monthDay(atMs),
  };
}

function sentenceAge(
  iso: string,
  nowMs: number,
  format: Formats,
  t: Translate,
): string {
  const age = shortAge(iso, nowMs, format, t);
  if (!age) return "";
  if (age.justNow || !age.withinWeek) return age.label;
  return t("web.agents.myAgents.ageAgo", { age: age.label });
}

export function harnessFor(item: ListedAgent): string {
  const signIn = item.sign_ins[0];
  return signIn
    ? harnessForSignIn(signIn)
    : item.vendor.code?.trim() || item.vendor.name;
}

export function spaceAgentStatusLabel(
  t: Translate,
  status:
    | "waiting_on_you"
    | "waiting_on"
    | "failed"
    | "quiet"
    | "blocked"
    | "working"
    | "idle",
  who?: string,
): string {
  switch (status) {
    case "waiting_on_you":
      return t("web.agents.myAgents.waitingOnYou");
    case "waiting_on":
      return who
        ? t("web.agents.myAgents.statusWaitingOnPerson", {
            name: `\u2068${who}\u2069`,
          })
        : t("web.agents.myAgents.waiting");
    case "failed":
      return t("web.agents.myAgents.statusFailed");
    case "quiet":
      return t("web.agents.myAgents.statusQuiet");
    case "blocked":
      return t("web.agents.myAgents.statusBlockedByTask");
    case "working":
      return t("web.agents.myAgents.statusWorking");
    case "idle":
      return t("web.agents.myAgents.statusIdle");
  }
}

function statusDisplay(
  item: ListedAgent,
  nowMs: number,
  format?: Formats,
  t?: Translate,
): { status: AgentStatus; statusLabel?: string } {
  switch (item.status) {
    case "waiting_on_you":
      return {
        status: "Waiting on you",
        statusLabel: t?.("web.agents.myAgents.waitingOnYou"),
      };
    case "failed":
      return {
        status: "Failed",
        statusLabel: t?.("web.agents.myAgents.statusFailed"),
      };
    case "quiet": {
      const minutes = item.last_write_at
        ? registryAgeMinutes(item.last_write_at, nowMs)
        : undefined;
      return {
        status: "Quiet",
        statusLabel: t
          ? minutes !== undefined && minutes > 0 && format
            ? t("web.agents.myAgents.statusQuietFor", {
                age: format.age(minutes),
              })
            : t("web.agents.myAgents.statusQuiet")
          : undefined,
      };
    }
    case "waiting_on":
      return {
        status: "Waiting on another person",
        statusLabel: t
          ? item.waiting_on_name
            ? t("web.agents.myAgents.statusWaitingOnPerson", {
                name: `\u2068${item.waiting_on_name}\u2069`,
              })
            : t("web.agents.myAgents.statusWaitingOnAnother")
          : undefined,
      };
    case "blocked":
      return {
        status: "Blocked by a task",
        statusLabel: t?.("web.agents.myAgents.statusBlockedByTask"),
      };
    case "working":
      return {
        status: "Working",
        statusLabel: t?.("web.agents.myAgents.statusWorking"),
      };
    case "idle": {
      if (
        item.awaiting_first_space ||
        (item.spaces.length === 0 && item.private_spaces === 0)
      ) {
        return {
          status: "Idle",
          statusLabel: t?.("web.agents.myAgents.statusIdleNoSpace"),
        };
      }
      const age =
        item.last_task_at && format && t
          ? shortAge(item.last_task_at, nowMs, format, t)?.label
          : undefined;
      return {
        status: "Idle",
        statusLabel: t
          ? age
            ? t("web.agents.myAgents.statusIdleAge", { age })
            : t("web.agents.myAgents.statusIdle")
          : undefined,
      };
    }
  }
}

function connectionDisplay(
  item: ListedAgent,
  t?: Translate,
): {
  connection: AgentRecord["connection"];
  connectionLabel?: string;
} {
  switch (item.connection) {
    case "needs_sign_in":
      return {
        connection: "expired",
        connectionLabel: t?.("web.agents.myAgents.needsSignIn"),
      };
    case "reads_only":
      return {
        connection: "read-only",
        connectionLabel: t?.("web.agents.myAgents.readsOnly"),
      };
    case "unused":
      return {
        connection: "live",
        connectionLabel: t?.("web.agents.myAgents.connectionUnused"),
      };
    case "waiting_for_ok":
      return {
        connection: "live",
        connectionLabel: t?.("web.agents.myAgents.connectionWaitingForOk"),
      };
    case "disconnected":
      return { connection: "live" };
    case "connected":
      return {
        connection: "live",
        connectionLabel: t?.("web.agents.myAgents.connectionConnected"),
      };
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
  format?: Formats,
  t?: Translate,
  facts?: AgentPageFacts,
): string {
  if (!t || !format) return "";
  if (
    item.disconnected === null &&
    (item.status === "waiting_on_you" || item.status === "waiting_on")
  ) {
    const question = facts?.waitingQuestions[item.id];
    if (question) return question;
  }
  if (item.current_task) {
    const title = resolvedTaskTitle(item, facts) ?? item.current_task.key;
    return t("web.agents.myAgents.lineTaskInSpace", {
      title: `\u2068${title}\u2069`,
      space: `\u2068${item.current_task.space.name}\u2069`,
    });
  }
  if (item.awaiting_first_space) {
    return t("web.agents.myAgents.lineWaitingForFirstSpace");
  }
  if (item.last_task_at) {
    const ago = sentenceAge(item.last_task_at, nowMs, format, t);
    return ago
      ? t("web.agents.myAgents.lineLastTask", { ago })
      : t("web.agents.myAgents.statusIdle");
  }
  return t("web.agents.myAgents.lineNoTasksYet");
}

type DisconnectReasonCode =
  | "removed"
  | "left"
  | "account_deleted"
  | "you"
  | "person"
  | "admin"
  | "product"
  | "unknown";

function disconnectActorInfo(
  ending: NonNullable<ListedAgent["disconnected"]>,
  viewerId: string | undefined,
  facts: AgentPageFacts | undefined,
  peopleById?: ReadonlyMap<string, Pick<Person, "id" | "name">>,
): {
  by: string | null;
  reasonCode: DisconnectReasonCode;
  name?: string;
  registryActor: RegistryDisconnectActor;
} {
  const actorName = ending.actor
    ? (facts?.actorNames[ending.actor] ??
      peopleById?.get(ending.actor)?.name.trim())
    : undefined;
  switch (ending.reason) {
    case "removed":
      return {
        by: null,
        reasonCode: "removed",
        registryActor: { kind: "product" },
      };
    case "left":
      return {
        by: null,
        reasonCode: "left",
        registryActor: { kind: "product" },
      };
    case "account_deleted":
      return {
        by: null,
        reasonCode: "account_deleted",
        registryActor: { kind: "product" },
      };
    case "disconnected":
      if (viewerId && ending.actor === viewerId) {
        return {
          by: viewerId,
          reasonCode: "you",
          registryActor: { kind: "you" },
        };
      }
      if (actorName) {
        return {
          by: ending.actor,
          reasonCode: "person",
          name: actorName,
          registryActor: { kind: "person", name: actorName },
        };
      }
      return ending.actor
        ? {
            by: ending.actor,
            reasonCode: "admin",
            registryActor: { kind: "admin" },
          }
        : {
            by: ending.actor,
            reasonCode: "product",
            registryActor: { kind: "product" },
          };
    default:
      return actorName
        ? {
            by: ending.actor,
            reasonCode: "person",
            name: actorName,
            registryActor: { kind: "person", name: actorName },
          }
        : {
            by: ending.actor,
            reasonCode: "unknown",
            registryActor: { kind: "unknown" },
          };
  }
}

export function registryDisconnection(
  ending: NonNullable<ListedAgent["disconnected"]>,
  viewerId: string | undefined,
  facts: AgentPageFacts | undefined,
  peopleById?: ReadonlyMap<string, Pick<Person, "id" | "name">>,
): RegistryDisconnection {
  const { by, registryActor } = disconnectActorInfo(
    ending,
    viewerId,
    facts,
    peopleById,
  );
  return {
    by,
    actor: registryActor,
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
    t: Translate;
    peopleById: ReadonlyMap<string, Pick<Person, "id" | "name">>;
  },
): RegistryAgentRecord {
  const { viewerId, facts, t, peopleById } = options;
  const sponsorName =
    peopleById.get(item.sponsor)?.name.trim() ||
    item.sponsor_name?.trim() ||
    t("web.agents.registry.formerMember");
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
  counts: AgentCounts | undefined,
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
    return count > 0 ? [{ status: state, count }] : [];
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
  t,
}: {
  counts?: AgentCounts;
  items: readonly ListedAgent[];
  knownSponsors?: ReadonlyMap<string, string>;
  knownVendors?: ReadonlySet<string>;
  peopleById: ReadonlyMap<string, Pick<Person, "id" | "name">>;
  spaces: readonly Pick<AgentMemberSpace, "id" | "slug" | "name">[];
  query: RegistryQuery;
  compare: (a: string, b: string) => number;
  t: Translate;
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
        label: t("web.agents.registry.statusLabel", { status: state }),
      })),
    connection: Object.keys(registryConnectionLabels).map((value) => ({
      value,
      label: t("web.agents.registry.connectionLabel", { connection: value }),
    })),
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
    decision: t("web.agents.registry.decisionBy", {
      verb: verb.replaceAll(" ", "_"),
      fallback: verb,
      hasName: resolution.by?.name ? "yes" : "no",
      name: resolution.by?.name ? `\u2068${resolution.by.name}\u2069` : "",
    }),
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
    sortExplicit: sortParsed.success,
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

export function agentStatusTask(
  item: ListedAgent,
  namespace: string,
  webBase: string,
) {
  const task = item.status_task;
  if (!task || item.disconnected) return;
  return {
    id: task.task_id,
    key: task.key,
    spaceId: task.space.id,
    href: basedRouteHref(webBase, "task", {
      namespace,
      space: task.space.slug,
      key: task.key,
    }),
  };
}

export function agentRow(
  item: ListedAgent,
  options: {
    nowMs: number;
    viewerId?: string;
    namespaceSlug: string;
    webBase: string;
    facts?: AgentPageFacts;
    t?: Translate;
    format?: Formats;
  },
): { record: AgentRecord; historyLine?: string } {
  const { nowMs, viewerId, namespaceSlug, webBase, facts, t, format } = options;
  const { status, statusLabel } = statusDisplay(item, nowMs, format, t);
  const { connection, connectionLabel } = connectionDisplay(item, t);
  const spaces: AgentSpace[] = item.spaces.map((space) => ({
    id: space.id,
    name: space.name,
    href: basedRouteHref(webBase, "space", {
      namespace: namespaceSlug,
      space: space.slug,
    }),
    role: t
      ? t("web.agents.myAgents.role", { role: space.role })
      : space.role === "viewer"
        ? "Viewer"
        : "Contributor",
    roleCode: space.role,
  }));

  const pluginSignIn = item.sign_ins.find((signIn) => signIn.plugin_request);
  const statusTask = agentStatusTask(item, namespaceSlug, webBase);
  const failure = statusTask && facts?.failedTasks[statusTask.id];
  const latestSignInAt = item.sign_ins
    .filter((signIn) => signIn.state !== "disconnected" && signIn.last_used_at)
    .map((signIn) => signIn.last_used_at)
    .filter((value): value is string => Boolean(value))
    .sort((a, b) => (parseIsoMs(b) ?? 0) - (parseIsoMs(a) ?? 0))[0];
  const lastSeenIso =
    latestSignInAt ?? item.last_used_at ?? item.last_task_at ?? undefined;
  const lastSeen =
    lastSeenIso && t && format
      ? sentenceAge(lastSeenIso, nowMs, format, t)
      : undefined;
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
    blockingTask: status === "Blocked by a task" ? statusTask : undefined,
    failedTask:
      status === "Failed" && statusTask
        ? { ...statusTask, title: failure?.title, reason: failure?.reason }
        : undefined,
    lastSeen,
    line: lineDisplay(item, nowMs, format, t, facts),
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
      tool: oauthToolLabel(signIn.tool, t),
      reportedName: signIn.tool.reported_name,
      used:
        t && format
          ? signIn.last_used_at
            ? sentenceAge(signIn.last_used_at, nowMs, format, t)
            : t("web.agents.myAgents.neverUsed")
          : "",
      personalContext: signIn.receives_personal_context,
    })),
    pluginRequest: pluginSignIn?.plugin_request,
    pluginTool: pluginSignIn ? pluginToolForSignIn(pluginSignIn) : undefined,
    refusal: item.refusal ?? undefined,
  };

  if (!item.disconnected || !t || !format) return { record };

  const actor = disconnectActorInfo(item.disconnected, viewerId, facts);
  const when = sentenceAge(item.disconnected.at, nowMs, format, t);
  return {
    record,
    historyLine: t("web.agents.myAgents.historyLine", {
      actor: actor.reasonCode,
      name: actor.name ? `\u2068${actor.name}\u2069` : "",
      brand: t("brand"),
      hasWhen: when ? "yes" : "no",
      when,
    }),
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
  t: Translate,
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
      label: t("web.agents.myAgents.statusFilter"),
      options: [
        {
          value: "waiting_on_you",
          label: t("web.agents.myAgents.waitingOnYou"),
          count: statusCounts?.waiting_on_you,
        },
        {
          value: "failed",
          label: t("web.agents.myAgents.statusFailed"),
          count: statusCounts?.failed,
        },
        {
          value: "quiet",
          label: t("web.agents.myAgents.statusQuiet"),
          count: statusCounts?.quiet,
        },
        {
          value: "waiting_on",
          label: t("web.agents.myAgents.statusWaitingOnSomeone"),
          count: statusCounts?.waiting_on,
        },
        {
          value: "blocked",
          label: t("web.agents.myAgents.statusBlockedByTask"),
          count: statusCounts?.blocked,
        },
        {
          value: "working",
          label: t("web.agents.myAgents.statusWorking"),
          count: statusCounts?.working,
        },
        {
          value: "idle",
          label: t("web.agents.myAgents.statusIdle"),
          count: statusCounts?.idle,
        },
      ],
    },
    {
      id: "space",
      label: t("web.agents.myAgents.spaceFilter"),
      options: spaces.map(({ slug, name }) => ({ value: slug, label: name })),
    },
    {
      id: "tool",
      label: t("web.agents.myAgents.toolFilter"),
      options: toolOptions,
    },
    {
      id: "connection",
      label: t("web.agents.myAgents.connectionFilter"),
      options: [
        {
          value: "connected",
          label: t("web.agents.myAgents.connectionConnected"),
        },
        {
          value: "needs_sign_in",
          label: t("web.agents.myAgents.needsSignIn"),
        },
        {
          value: "waiting_for_ok",
          label: t("web.agents.myAgents.connectionWaitingForOk"),
        },
        { value: "unused", label: t("web.agents.myAgents.connectionUnused") },
        {
          value: "reads_only",
          label: t("web.agents.myAgents.readsOnly"),
        },
        {
          value: "disconnected",
          label: t("web.agents.myAgents.connectionDisconnected"),
        },
      ],
    },
  ];
}

const knownWaitingKinds = new Set([
  "question",
  "approval",
  "proposal",
  "result",
  "goal_confirmation",
  "membership",
  "join",
]);

function formatWaitingKind(kind: string, t: Translate): string {
  if (knownWaitingKinds.has(kind)) {
    return t("web.agents.myAgents.waitingKind", { kind });
  }
  const spaced = kind.replaceAll("_", " ").trim();
  return spaced
    ? spaced.charAt(0).toUpperCase() + spaced.slice(1)
    : t("web.agents.myAgents.waitingKind", { kind: "other" });
}

function formatJoinedDate(iso: string, nowMs: number, format: Formats): string {
  const atMs = parseIsoMs(iso);
  if (atMs === undefined) return "—";
  return format.date(atMs, nowMs);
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

function signInPostsLine(
  signIn: AgentSignIn,
  sponsor: string | null,
  t: Translate,
): string {
  const sponsorKind =
    sponsor === null
      ? "you"
      : sponsor === "its_sponsor"
        ? "its_sponsor"
        : "person";
  return t("web.agents.myAgents.postsLine", {
    shared: signIn.posts ? "yes" : "no",
    sponsor: sponsorKind,
    owner: sponsor && sponsor !== "its_sponsor" ? `\u2068${sponsor}\u2069` : "",
    setBy:
      signIn.posts_set_by === "tool"
        ? "tool"
        : signIn.posts_set_by === "person"
          ? "person"
          : "none",
  });
}

export function pluginToolForSignIn(signIn: AgentSignIn): PluginTool {
  const code = signIn.tool.software_id;
  if (code === "codex" || code === "claude-code") return code;
  const base = signIn.tool.name
    .trim()
    .replace(/\s*\([^()]*\)\s*$/u, "")
    .toLowerCase();
  return base === "codex" ? "codex" : "claude-code";
}

function harnessForSignIn({ tool, vendor }: AgentSignIn): string {
  if (tool.reported_name) return "";
  const software = resolveHarness(tool.software_id ?? undefined);
  return software.mark ? software.name : vendor.code?.trim() || tool.name;
}

/** Builds a base `AgentViewRecord` and sponsor flag from a `GET /v1/namespaces/{ns}/agents/{agent}` payload. */
export function agentDetail(
  detail: AgentDetail,
  options: {
    nowMs: number;
    viewerId: string;
    namespaceSlug: string;
    webBase: string;
    facts?: AgentPageFacts;
    t: Translate;
    format: Formats;
  },
): { record: AgentViewRecord; isSponsor: boolean } {
  const { nowMs, viewerId, facts, t, format } = options;
  const isSponsor = detail.sponsor === viewerId;
  const { record: baseRow } = agentRow(detail, options);
  const disconnected = detail.disconnected !== null;
  const joined = formatJoinedDate(detail.joined_at, nowMs, format);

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

  const disconnectedActor = detail.disconnected
    ? disconnectActorInfo(detail.disconnected, viewerId, facts)
    : undefined;
  const disconnectedWhen = detail.disconnected
    ? sentenceAge(detail.disconnected.at, nowMs, format, t)
    : "";
  const disconnectedNote = disconnectedActor
    ? t("web.agents.myAgents.disconnectedNote", {
        actor: disconnectedActor.reasonCode,
        name: disconnectedActor.name
          ? `\u2068${disconnectedActor.name}\u2069`
          : "",
        brand: t("brand"),
        hasWhen: disconnectedWhen ? "yes" : "no",
        when: disconnectedWhen,
      })
    : undefined;

  const waitingEntries = detail.waiting.map((entry) => ({
    id: entry.id,
    key: entry.key,
    kind: formatWaitingKind(entry.kind, t),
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
      ? t("web.agents.myAgents.usedSummary", {
          age: sentenceAge(signIn.last_used_at, nowMs, format, t),
        })
      : t("web.agents.myAgents.neverUsed");
    const posts = signInPostsLine(
      signIn,
      isSponsor ? null : detail.sponsor_name?.trim() || "its_sponsor",
      t,
    );
    const sharedWith = signIn.agents
      .filter(
        (carried) => carried.id !== detail.id && carried.ended_at === null,
      )
      .map((carried) => `\u2068${carried.name}\u2069`);
    const sharedList = format.list(sharedWith, "and");
    return {
      id: signIn.id,
      name: oauthToolLabel(signIn.tool, t),
      reportedName: signIn.tool.reported_name,
      harness: harnessForSignIn(signIn),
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
              label: t("web.agents.myAgents.sharedWith", { names: sharedList }),
              description: t("web.agents.myAgents.sharedDescription", {
                agent: `\u2068${detail.name}\u2069`,
                names: sharedList,
              }),
            },
          }
        : {}),
    };
  });

  const signInHistory = endedSignIns.map((signIn) => {
    const actor = signIn.ending
      ? disconnectActorInfo(signIn.ending, viewerId, facts)
      : undefined;
    const when = signIn.ending
      ? sentenceAge(signIn.ending.at, nowMs, format, t)
      : "";
    const used = signIn.last_used_at
      ? sentenceAge(signIn.last_used_at, nowMs, format, t)
      : "";
    return {
      id: signIn.id,
      name: oauthToolLabel(signIn.tool, t),
      reportedName: signIn.tool.reported_name,
      detail: t("web.agents.myAgents.signInHistoryDetail", {
        actor: actor?.reasonCode ?? "unknown",
        name: actor?.name ? `\u2068${actor.name}\u2069` : "",
        brand: t("brand"),
        hasWhen: when ? "yes" : "no",
        when,
        hasUsed: used ? "yes" : "no",
        used,
      }),
    };
  });

  const record: AgentViewRecord = {
    identity,
    workWord: disconnected
      ? t("web.agents.myAgents.connectionDisconnected")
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
    spaceCount: format.number(detail.spaces.length + detail.private_spaces),
    signIns,
    signInCount: format.number(liveSignIns.length),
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
  const [joinedLast] = writable.toSorted((one, other) => {
    const a = other.joined_at ?? "";
    const b = one.joined_at ?? "";
    return a === b ? 0 : a < b ? -1 : 1;
  });
  return (
    (connectSpaceId
      ? writable.find(({ id }) => id === connectSpaceId)
      : undefined) ??
    joinedLast ??
    memberSpaces[0]
  );
}
