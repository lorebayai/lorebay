import type { Person } from "../../api/people";
import type {
  SpaceMemberAgent,
  SpaceMemberGroup,
  SpaceMemberRole,
} from "../../api/space-members";
import { noticeDate } from "../../tables/notice-change";
import {
  roles,
  type AddPersonCandidate,
  type RoleChoice,
  type RosterAgent,
  type RosterPerson,
  type SpaceRole,
} from "../../views/spaces/spaces/members/members-model";
import type { MembersAddress } from "../../views/spaces/spaces/members/members-view";
import type { RemovalData } from "../../views/spaces/spaces/remove-someone/remove-someone-view";
import type { RemovalPreview } from "../actions/space-members";
import { oneOf, pageNumber, words, type Search } from "./query-values";

/** Parsed URL query parameters for a space's Members page. */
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

/** Maps an API role string to the view's capitalized role label. */
export function viewRole(role: SpaceMemberRole): SpaceRole {
  return roleToView[role];
}

/** Maps a view role label back to the API's lowercase role string. */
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

/** Parses URL search parameters into a clean query, ignoring invalid values. */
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

/** Serializes non-default query parameters back into URL search parameters. */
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

/** Projects the URL query and local view state into `MembersView`'s address shape. */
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

/** Computes the query patch when the toolbar filters, search, sort, or page change. */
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

/** Returns the roles the signed-in reader can assign when adding people. */
export function addRolesFor(
  readerRole: SpaceMemberRole | null | undefined,
  options: { isOrgLead: boolean; personal: boolean },
): readonly SpaceRole[] | undefined {
  if (options.personal || !options.isOrgLead) return undefined;
  if (readerRole === "owner") return roles;
  if (readerRole === "admin") return ["Admin", "Contributor", "Viewer"];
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

function projectAgent(
  entry: SpaceMemberAgent,
  sponsorRole: SpaceMemberRole,
  timeZone: string,
  clock: number,
): RosterAgent {
  const effectiveRole: SpaceMemberRole =
    sponsorRole === "viewer" ? "viewer" : entry.role;
  const role = viewRole(effectiveRole);
  const status =
    entry.state === "pending"
      ? "Waiting for an OK"
      : effectiveRole === "viewer"
        ? "Reads only"
        : "Active";
  const tone =
    entry.state === "pending"
      ? ("attention" as const)
      : effectiveRole === "viewer"
        ? undefined
        : ("good" as const);
  const joinedIso = entry.former?.joined_at ?? entry.joined_at ?? undefined;
  return {
    id: entry.agent.id,
    name: entry.agent.name,
    role,
    status,
    ...(tone ? { tone } : {}),
    reason: "",
    ...(joinedIso ? { joined: noticeDate(joinedIso, timeZone, clock) } : {}),
  };
}

/** Projects current and former space-member API walks into view rows. */
export function rosterRows(
  current: readonly SpaceMemberGroup[],
  former: readonly SpaceMemberGroup[],
  options: {
    reader?: string;
    role?: SpaceMemberRole | null;
    timeZone: string;
    clock: number;
  },
): RosterPerson[] {
  const { reader, role, timeZone, clock } = options;

  const activeRows = current.map((item): RosterPerson => {
    const samePerson = reader !== undefined && item.person.id === reader;
    return {
      id: item.person.id,
      username: item.person.username,
      name: item.person.name,
      role: viewRole(item.role),
      joined: noticeDate(item.joined_at, timeZone, clock),
      agents: item.agents.map((agent) =>
        projectAgent(agent, item.role, timeZone, clock),
      ),
      roleChoices: roleChoicesFor(role, item.role, {
        samePerson,
        former: false,
      }),
      mayRemove: mayRemoveMember(role, item.role, {
        samePerson,
        former: false,
      }),
    };
  });

  // The `former: true` query also returns active people who have removed agents without `item.former`.
  const formerRows = former.flatMap((item): RosterPerson[] => {
    if (!item.former) return [];
    return [
      {
        id: item.person.id,
        username: item.person.username,
        name: item.person.name,
        role: viewRole(item.role),
        joined: noticeDate(item.former.joined_at, timeZone, clock),
        left: noticeDate(item.former.left_at, timeZone, clock),
        agents: item.agents.map((agent) =>
          projectAgent(agent, item.role, timeZone, clock),
        ),
        mayRemove: false,
      },
    ];
  });

  return [...activeRows, ...formerRows];
}

/** Projects active organization members into Add people search candidates. */
export function candidates(people: readonly Person[]): AddPersonCandidate[] {
  return people
    .filter((person) => person.removed_at === null)
    .map((person) => ({
      id: person.id,
      name: person.name,
      email: person.username,
    }));
}

function pluralCount(value: number, singular: string, plural: string): string {
  return `${String(value)} ${value === 1 ? singular : plural}`;
}

/** Projects the server's removal preview into `RemoveSomeoneView` dialog data. */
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
    const effects: { label: string }[] = [];
    if (item.tasks_canceled > 0) {
      effects.push({
        label: `${pluralCount(item.tasks_canceled, "task", "tasks")} canceled`,
      });
    }
    if (item.planned_tasks_returned > 0) {
      effects.push({
        label: `${pluralCount(item.planned_tasks_returned, "planned task", "planned tasks")} returned to Planned`,
      });
    }
    if (item.requests_withdrawn > 0) {
      effects.push({
        label: `${pluralCount(item.requests_withdrawn, "request", "requests")} withdrawn`,
      });
    }
    return { agent, effects };
  });

  const requestTotal = preview.requests.reduce(
    (sum, group) => sum + group.count,
    0,
  );
  const chosenGroup =
    (reader
      ? preview.requests.find((group) => group.recipient.id === reader)
      : undefined) ?? preview.requests[0];

  return {
    agents,
    goals: [],
    ...(requestTotal > 0 && chosenGroup
      ? {
          requests: {
            id: "requests",
            label: `${pluralCount(requestTotal, "open request", "open requests")} passing on`,
            defaultName: chosenGroup.recipient.name,
          },
        }
      : {}),
  };
}
