import { formats } from "@lorebay/ui/format";
import type { Person } from "../../api/people";
import type { SpaceAdders } from "../../api/space-settings";
import type {
  SpaceMemberAgent,
  SpaceMemberGroup,
  SpaceMemberRole,
} from "../../api/space-members";
import {
  roles,
  withinCap,
  type AddPersonCandidate,
  type RoleChoice,
  type RosterAgent,
  type RosterPerson,
  type SpaceRole,
} from "../../views/spaces/spaces/members/members-model";
import type { MembersAddress } from "../../views/spaces/spaces/members/members-view";
import type { RemovalData } from "../../views/spaces/spaces/remove-someone/remove-someone-view";
import type { RemovalPreview, ViewerPreview } from "../actions/space-members";
import { oneOf, pageNumber, words, type Search } from "./query-values";

export interface MembersQuery {
  q?: string;
  roles?: SpaceRole[];
  show?: "people" | "agents";
  former?: true;
  sort?: "name";
  page: number;
}

const roleToView: Readonly<Record<SpaceMemberRole, SpaceRole>> = {
  owner: "Owner",
  admin: "Admin",
  contributor: "Contributor",
  viewer: "Viewer",
};

const roleToApi: Readonly<Record<SpaceRole, SpaceMemberRole>> = {
  Owner: "owner",
  Admin: "admin",
  Contributor: "contributor",
  Viewer: "viewer",
};

export function viewRole(role: SpaceMemberRole): SpaceRole {
  return roleToView[role];
}

export function apiRole(role: SpaceRole): SpaceMemberRole {
  return roleToApi[role];
}

function parseRoles(raw: Search[string]): SpaceRole[] | undefined {
  if (typeof raw !== "string") return undefined;
  const matched = new Set<SpaceRole>();
  for (const part of raw.split(",")) {
    const normalized = part.trim().toLowerCase();
    if (normalized in roleToView) {
      matched.add(roleToView[normalized as SpaceMemberRole]);
    }
  }
  const ordered = roles.filter((role) => matched.has(role));
  return ordered.length ? ordered : undefined;
}

function sameRoles(
  a?: readonly SpaceRole[],
  b?: readonly SpaceRole[],
): boolean {
  if (!a?.length && !b?.length) return true;
  if (!a || !b || a.length !== b.length) return false;
  return a.every((role, index) => role === b[index]);
}

function canonicalRoles(
  values: readonly string[] | undefined,
): SpaceRole[] | undefined {
  if (!values?.length) return undefined;
  const selected = new Set<SpaceRole>();
  for (const value of values) {
    const match = roles.find((role) => role === value);
    if (match) selected.add(match);
  }
  const ordered = roles.filter((role) => selected.has(role));
  return ordered.length ? ordered : undefined;
}

export function membersQuery(search: Search): MembersQuery {
  return {
    q: words(search.q),
    roles: parseRoles(search.role),
    show: oneOf(search.show, ["people", "agents"]),
    former:
      search.former === "1" || search.former === "true" ? true : undefined,
    sort: oneOf(search.sort, ["name"]),
    page: pageNumber(search.page),
  };
}

export function membersSearch({
  q,
  roles: selectedRoles,
  show,
  former,
  sort,
  page,
}: MembersQuery): URLSearchParams {
  const params = new URLSearchParams();
  if (q !== undefined) params.set("q", q);
  if (selectedRoles?.length) {
    params.set("role", selectedRoles.map((role) => apiRole(role)).join(","));
  }
  if (show !== undefined) params.set("show", show);
  if (former) params.set("former", "1");
  if (sort !== undefined) params.set("sort", sort);
  if (page > 1) params.set("page", String(page));
  return params;
}

export function membersAddress(
  query: MembersQuery,
  local: {
    record?: string;
    agentOffsets?: Readonly<Record<string, number>>;
  },
): MembersAddress {
  const filters: MembersAddress["filters"] = {
    ...(query.roles?.length ? { role: query.roles } : {}),
    ...(query.show === "people"
      ? { audience: ["People"] }
      : query.show === "agents"
        ? { audience: ["Agents"] }
        : {}),
    ...(query.former ? { access: ["Former"] } : {}),
  };
  return {
    query: query.q ?? "",
    filters,
    sort: query.sort ?? "role",
    page: Math.max(0, query.page - 1),
    record: local.record,
    agentOffsets: local.agentOffsets,
  };
}

export function queryPatchFromAddress(
  next: MembersAddress,
  current: MembersQuery,
): Partial<MembersQuery> {
  const nextQ = words(next.query);
  const nextRoles = canonicalRoles(next.filters.role);
  const audience = next.filters.audience?.at(-1);
  const nextShow: MembersQuery["show"] =
    audience === "People"
      ? "people"
      : audience === "Agents"
        ? "agents"
        : undefined;
  const nextFormer =
    next.filters.access?.at(-1) === "Former" ? true : undefined;
  const nextSort: MembersQuery["sort"] =
    next.sort === "name" ? "name" : undefined;
  const filterChanged =
    nextQ !== current.q ||
    !sameRoles(nextRoles, current.roles) ||
    nextShow !== current.show ||
    nextFormer !== current.former ||
    nextSort !== current.sort;
  return {
    q: nextQ,
    roles: nextRoles,
    show: nextShow,
    former: nextFormer,
    sort: nextSort,
    page: filterChanged ? 1 : Math.max(1, next.page + 1),
  };
}

export function addRolesFor(
  readerRole: SpaceMemberRole | null | undefined,
  options: { personal: boolean; adders?: SpaceAdders },
): readonly SpaceRole[] | undefined {
  if (options.personal) return undefined;
  if (readerRole === "owner") return roles;
  if (readerRole === "admin") return ["Admin", "Contributor", "Viewer"];
  if (readerRole === "contributor" && options.adders === "contributors")
    return ["Contributor", "Viewer"];
  return undefined;
}

function roleChoicesFor(
  readerRole: SpaceMemberRole | null | undefined,
  targetRole: SpaceMemberRole,
  options: { samePerson: boolean; former: boolean },
): readonly RoleChoice[] | undefined {
  if (options.samePerson || options.former) return undefined;
  if (readerRole === "owner") return roles.map((role) => ({ role }));
  if (readerRole === "admin" && targetRole !== "owner") {
    return (["Admin", "Contributor", "Viewer"] as const).map((role) => ({
      role,
    }));
  }
  return undefined;
}

function mayRemoveMember(
  readerRole: SpaceMemberRole | null | undefined,
  targetRole: SpaceMemberRole,
  options: { samePerson: boolean; former: boolean },
): boolean {
  if (options.samePerson || options.former) return false;
  if (readerRole === "owner") return true;
  return readerRole === "admin" && targetRole !== "owner";
}

// A role above a Host's cap would have no effect, and a single role left reads as plain text.
function choicesUnderCap(
  choices: readonly RoleChoice[] | undefined,
  cap: SpaceMemberRole | undefined,
): readonly RoleChoice[] | undefined {
  if (!choices || !cap) return choices;
  const allowed = choices.filter(({ role }) => withinCap(role, viewRole(cap)));
  return allowed.length > 1 ? allowed : undefined;
}

function capReason(
  item: SpaceMemberGroup,
  organization: string,
): string | undefined {
  const cap = item.space_role_cap;
  if (cap?.role !== authorizedRole(item)) return undefined;
  const first = item.person.name.split(" ")[0] ?? item.person.name;
  return cap.role === "viewer"
    ? `${first} is read-only in ${organization}, so Viewer is the only role available.`
    : `set by ${cap.set_by}`;
}

function pickerRoles(
  item: SpaceMemberGroup,
  choices: readonly RoleChoice[] | undefined,
) {
  const cap = item.space_role_cap;
  const roleChoices = choicesUnderCap(choices, cap?.role);
  return {
    roleChoices,
    ...(cap && roleChoices
      ? {
          capNote: `${viewRole(cap.role)} is the highest role available, set by ${cap.set_by}.`,
        }
      : {}),
  };
}

function authorizedRole(item: SpaceMemberGroup): SpaceMemberRole {
  const cap = item.space_role_cap?.role;
  if (
    cap &&
    roles.indexOf(viewRole(cap)) > roles.indexOf(viewRole(item.role))
  ) {
    return cap;
  }
  return item.role;
}

function projectAgent(
  locale: string,
  entry: SpaceMemberAgent,
  sponsorRole: SpaceMemberRole,
  timeZone: string,
  clock: number,
  mayChangeRole = false,
): RosterAgent {
  const effectiveRole: SpaceMemberRole =
    sponsorRole === "viewer" ? "viewer" : entry.role;
  const role = viewRole(effectiveRole);
  const status = entry.former
    ? "Former"
    : entry.state === "pending"
      ? "Waiting for an OK"
      : effectiveRole === "viewer"
        ? "Reads only"
        : "Active";
  const tone = entry.former
    ? undefined
    : entry.state === "pending"
      ? ("attention" as const)
      : effectiveRole === "viewer"
        ? undefined
        : ("good" as const);
  const joinedIso = entry.former?.joined_at ?? entry.joined_at ?? undefined;
  const leftIso = entry.former?.left_at ?? undefined;
  return {
    id: entry.agent.id,
    name: entry.agent.name,
    harness: entry.agent.vendor?.name,
    role,
    status,
    ...(tone ? { tone } : {}),
    reason: "",
    // An agent holds Contributor or Viewer, never above its sponsor.
    ...(mayChangeRole && entry.state !== "pending" && sponsorRole !== "viewer"
      ? { roleChoices: [{ role: "Contributor" }, { role: "Viewer" }] as const }
      : {}),
    ...(joinedIso
      ? { joined: formats(locale, timeZone).date(joinedIso, clock) }
      : {}),
    ...(leftIso
      ? { left: formats(locale, timeZone).date(leftIso, clock) }
      : {}),
  };
}

export function rosterRows(
  current: readonly SpaceMemberGroup[],
  former: readonly SpaceMemberGroup[],
  options: {
    reader?: string;
    role?: SpaceMemberRole | null;
    organization: string;
    locale: string;
    timeZone: string;
    clock: number;
    /** By waiting agent: where the reader gives it their OK. */
    okHrefs?: ReadonlyMap<string, string>;
  },
): RosterPerson[] {
  const { reader, role, organization, locale, timeZone, clock } = options;
  const mayChangeAgents = role === "owner" || role === "admin";

  // The `former: true` query also returns active people who have removed agents without `item.former`.
  const formerAgentsBySponsor = new Map<string, RosterAgent[]>();
  const formerRows = former.flatMap((item): RosterPerson[] => {
    const sponsorRole = authorizedRole(item);
    if (!item.former) {
      if (item.agents.length > 0) {
        const list = formerAgentsBySponsor.get(item.person.id) ?? [];
        for (const agent of item.agents) {
          list.push(projectAgent(locale, agent, sponsorRole, timeZone, clock));
        }
        formerAgentsBySponsor.set(item.person.id, list);
      }
      return [];
    }
    return [
      {
        id: item.person.id,
        username: item.person.username,
        name: item.person.name,
        role: viewRole(sponsorRole),
        joined: formats(locale, timeZone).date(item.former.joined_at, clock),
        left: formats(locale, timeZone).date(item.former.left_at, clock),
        agents: item.agents.map((agent) =>
          projectAgent(locale, agent, sponsorRole, timeZone, clock),
        ),
        mayRemove: false,
      },
    ];
  });

  const activeRows = current.map((item): RosterPerson => {
    const samePerson = reader !== undefined && item.person.id === reader;
    const formerAgents = formerAgentsBySponsor.get(item.person.id);
    const sponsorRole = authorizedRole(item);
    const reason = capReason(item, organization);
    return {
      id: item.person.id,
      username: item.person.username,
      name: item.person.name,
      role: viewRole(sponsorRole),
      ...(reason ? { capReason: reason } : {}),
      joined: formats(locale, timeZone).date(item.joined_at, clock),
      agents: item.agents.map((agent) => ({
        ...projectAgent(
          locale,
          agent,
          sponsorRole,
          timeZone,
          clock,
          mayChangeAgents,
        ),
        okHref:
          agent.state === "pending"
            ? options.okHrefs?.get(agent.agent.id)
            : undefined,
      })),
      ...(formerAgents?.length ? { formerAgents } : {}),
      ...pickerRoles(
        item,
        roleChoicesFor(role, item.role, { samePerson, former: false }),
      ),
      mayRemove: mayRemoveMember(role, item.role, {
        samePerson,
        former: false,
      }),
    };
  });

  return [...activeRows, ...formerRows];
}

export function candidates(people: readonly Person[]): AddPersonCandidate[] {
  return people
    .filter((person) => person.removed_at === null)
    .map(({ id, name, username, space_role_cap: cap }) => ({
      id,
      name,
      email: username,
      ...(cap ? { cap: { role: viewRole(cap.role), setBy: cap.set_by } } : {}),
    }));
}

function pluralCount(value: number, singular: string, plural: string): string {
  return `${String(value)} ${value === 1 ? singular : plural}`;
}

function agentEffects(item: {
  tasks_canceled: number;
  planned_tasks_returned: number;
  requests_withdrawn: number;
  goals_released?: number;
}): { label: string }[] {
  const effects: { label: string }[] = [];
  if (item.goals_released && item.goals_released > 0) {
    effects.push({
      label: `${pluralCount(item.goals_released, "goal", "goals")} will be released`,
    });
  }
  if (item.tasks_canceled > 0) {
    effects.push({
      label: `${pluralCount(item.tasks_canceled, "task", "tasks")} will be canceled`,
    });
  }
  if (item.planned_tasks_returned > 0) {
    effects.push({
      label: `${pluralCount(item.planned_tasks_returned, "planned task", "planned tasks")} will be free for others to take`,
    });
  }
  if (item.requests_withdrawn > 0) {
    effects.push({
      label: `${pluralCount(item.requests_withdrawn, "request", "requests")} will be withdrawn`,
    });
  }
  return effects;
}

export function buildRemovalData(
  preview: RemovalPreview,
  person: RosterPerson,
  reader?: string,
): RemovalData {
  const agents = preview.agents.map((item) => {
    const known = person.agents.find((agent) => agent.id === item.agent_id);
    const agent: RosterAgent = known ?? {
      id: item.agent_id,
      name: item.agent_name,
      role: person.role,
      status: "Active",
      reason: "",
    };
    return { agent, effects: agentEffects(item) };
  });

  const requestGroups = preview.requests
    .filter((group) => group.count > 0)
    .map((group) => {
      const countWord = pluralCount(
        group.count,
        "open request",
        "open requests",
      );
      return {
        id: `requests:${group.recipient.id}`,
        label: `${countWord} will pass to ${group.recipient.name}`,
        defaultName: group.recipient.name,
      };
    });

  const singleRequest =
    requestGroups.length === 1 &&
    reader &&
    preview.requests[0]?.recipient.id === reader
      ? requestGroups[0]
      : requestGroups.length === 1
        ? requestGroups[0]
        : undefined;

  return {
    agents,
    goals: [],
    ...(singleRequest ? { requests: singleRequest } : {}),
    ...(requestGroups.length > 0 ? { requestGroups } : {}),
  };
}

export function buildLeaveData(
  preview: RemovalPreview,
  person: RosterPerson,
  rows: readonly RosterPerson[],
  requestsCopy: {
    label: (count: number) => string;
    fallback: string;
  },
): RemovalData {
  const recipients = rows
    .filter(
      (entry) =>
        !entry.left && entry.id !== person.id && entry.role !== "Viewer",
    )
    .map((entry) => ({ id: entry.id, name: entry.name }));

  const agents = preview.agents.map((item) => {
    const known = person.agents.find((agent) => agent.id === item.agent_id);
    const agent: RosterAgent = known ?? {
      id: item.agent_id,
      name: item.agent_name,
      role: person.role,
      status: "Active",
      reason: "",
    };
    return { agent, effects: agentEffects(item) };
  });

  const goals = preview.goals.map((goal) => ({
    id: `goal:${goal.goal_id}`,
    label: `${goal.key} · ${goal.title}`,
    defaultId: goal.recipient.id,
    defaultName: goal.recipient.name,
    recipients,
  }));

  const positiveRequests = preview.requests.filter((group) => group.count > 0);
  const totalRequests = positiveRequests.reduce(
    (sum, group) => sum + group.count,
    0,
  );
  const ownerIds = new Set(
    rows
      .filter(
        (entry) =>
          !entry.left && entry.id !== person.id && entry.role === "Owner",
      )
      .map((entry) => entry.id),
  );
  const defaultRecipient =
    positiveRequests.find((group) => ownerIds.has(group.recipient.id))
      ?.recipient ?? positiveRequests[0]?.recipient;
  const requestGroups =
    totalRequests > 0 && defaultRecipient
      ? [
          {
            id: "requests",
            label: requestsCopy.label(totalRequests),
            defaultId: defaultRecipient.id,
            defaultName: defaultRecipient.name,
            note: requestsCopy.fallback,
            recipients,
          },
        ]
      : [];

  return {
    agents,
    goals,
    ...(requestGroups.length > 0 ? { requestGroups } : {}),
  };
}

export function buildViewerRemovalData(
  preview: ViewerPreview,
  person: RosterPerson,
  rows: readonly RosterPerson[],
): RemovalData {
  const countsByAgent = new Map(
    preview.agents.map((item) => [item.agent_id, item]),
  );
  const agents = person.agents.map((agent) => {
    const counts = countsByAgent.get(agent.id);
    return {
      agent,
      effects: counts ? agentEffects(counts) : [],
    };
  });

  const requestGroups =
    preview.passingRequests > 0
      ? (() => {
          const owners = rows.filter(
            (row) => !row.left && row.id !== person.id && row.role === "Owner",
          );
          const targetName =
            owners.length === 1 && owners[0] ? owners[0].name : "an Owner";
          const countWord = pluralCount(
            preview.passingRequests,
            "open request",
            "open requests",
          );
          return [
            {
              id: "requests",
              label: `${countWord} will pass to ${targetName}`,
            },
          ];
        })()
      : [];

  return {
    agents,
    goals: [],
    ...(requestGroups.length > 0 ? { requestGroups } : {}),
  };
}

// Core words every plain role refusal this way; any other detail names its own reason.
const genericRoleRefusal = "The space role does not allow this operation";

export function memberActionRefusal(
  code: string,
  detail: string | undefined,
  fallback: string,
  context: {
    action: "remove" | "changeRole" | "add" | "leave";
    targetName?: string;
    spaceName: string;
    agent?: boolean;
  },
): string {
  if (code === "access.role_not_allowed") {
    if (detail && detail !== genericRoleRefusal) return detail;
    const target = context.targetName ?? "this person";
    if (context.action === "remove") {
      return `Your role doesn’t allow removing ${target} from ${context.spaceName}. Ask a space Owner to do it.`;
    }
    if (context.action === "leave") {
      return detail ?? fallback;
    }
    if (context.action === "changeRole") {
      const asked = context.agent ? "Owner or Admin" : "Owner";
      return `Your role doesn’t allow changing ${target}’s role in ${context.spaceName}. Ask a space ${asked} to do it.`;
    }
    return `Your role doesn’t allow adding ${context.targetName ?? "people"} to ${context.spaceName}. Ask a space Owner or Admin to do it.`;
  }
  if (code === "space.last_owner") {
    return `Make someone else Owner in ${context.spaceName} first.`;
  }
  if (code === "unavailable") {
    return "Lorebay couldn’t get the result of this change. Try again.";
  }
  return detail ?? fallback;
}
