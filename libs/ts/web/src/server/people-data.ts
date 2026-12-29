import "server-only";

import { cache } from "react";

import { listAgents } from "../api/agents";
import { listPeople, type Person } from "../api/people";
import { listMembers, type SpaceMemberGroup } from "../api/space-members";
import type { HostRoleAdapter, MemberPage } from "../host";
import { call } from "./caller";
import type {
  CoreOrgRole,
  MemberRecord,
  MemberSort,
  SponsoredAgent,
} from "../views/people/members/model";

export interface PeopleQuery {
  q?: string;
  role?: string;
  former?: boolean;
  sort?: MemberSort;
  page: number;
}

const maxPageLimit = 100;

export function isCoreRole(role: string | undefined): role is CoreOrgRole {
  return role === "admin" || role === "member";
}

function projectAgent({
  id,
  name,
  vendor,
}: {
  id: string;
  name: string;
  vendor: { code: string | null; name: string };
}): SponsoredAgent {
  return {
    id,
    name,
    vendor: vendor.name,
    harness: vendor.code ?? vendor.name,
  };
}

export function projectMember(
  person: Person,
  agentsBySponsor: ReadonlyMap<string, readonly SponsoredAgent[]> | undefined,
): MemberRecord {
  return {
    id: person.id,
    username: person.username,
    name: person.name,
    role: person.role ?? "member",
    added_at: person.added_at,
    removed_at: person.removed_at,
    left: person.left,
    agents: person.agents,
    photo: null,
    sponsoredAgents: person.removed_at
      ? []
      : [...(agentsBySponsor?.get(person.id) ?? [])],
  };
}

export const readAllPeople = cache(
  async (namespace: string, space?: string): Promise<Person[]> => {
    const people: Person[] = [];
    let cursor: string | undefined;
    do {
      const page = await call(listPeople, {
        namespace,
        limit: maxPageLimit,
        cursor,
        former: true,
        space,
      });
      people.push(...page.items);
      cursor = page.next_cursor ?? undefined;
    } while (cursor !== undefined);
    return people;
  },
);

export const readMemberByUsername = cache(
  async (namespace: string, username: string): Promise<Person | undefined> => {
    const people = await readAllPeople(namespace);
    return (
      people.find(
        (person) => person.username === username && !person.removed_at,
      ) ?? people.find((person) => person.username === username)
    );
  },
);

export const readMemberById = cache(
  async (namespace: string, id: string): Promise<Person | undefined> => {
    const page = await call(listPeople, {
      namespace,
      limit: 1,
      former: true,
      person_id: [id],
    });
    return page.items[0];
  },
);

export const readSponsoredAgents = cache(
  async (
    namespace: string,
    all: boolean,
  ): Promise<Map<string, SponsoredAgent[]>> => {
    const bySponsor = new Map<string, SponsoredAgent[]>();
    const seen = new Set<string>();
    let cursor: string | undefined;
    do {
      const page = await call(listAgents, {
        namespace,
        limit: maxPageLimit,
        sort: "name",
        cursor,
        all,
      });
      for (const agent of page.items) {
        if (agent.disconnected !== null || seen.has(agent.id)) continue;
        seen.add(agent.id);
        const list = bySponsor.get(agent.sponsor) ?? [];
        list.push(projectAgent(agent));
        bySponsor.set(agent.sponsor, list);
      }
      cursor = page.next_cursor ?? undefined;
    } while (cursor !== undefined);
    return bySponsor;
  },
);

export type PeopleRosterPage = {
  items: RosterPerson[];
  page: { number: number; size: number; total: number };
};

export type RosterPerson = Person & { hostRoleId?: string };

export async function readActivePeopleCount(namespace: string) {
  return (await call(listPeople, { namespace, limit: 1 })).total;
}

export async function readPeoplePage(
  namespace: string,
  query: PeopleQuery,
  pageSize: number,
): Promise<PeopleRosterPage> {
  const find = query.q?.trim() || undefined;
  const role = isCoreRole(query.role) ? query.role : undefined;
  const start = (query.page - 1) * pageSize;
  const end = start + pageSize;
  const items: Person[] = [];
  let cursor: string | undefined;
  let total: number | undefined;
  let offset = 0;

  for (;;) {
    const page = await call(listPeople, {
      namespace,
      limit: maxPageLimit,
      cursor,
      former: query.former,
      find,
      role,
      sort: query.sort ?? "name",
    });
    total ??= page.total;
    if (start >= total) break;
    const from = Math.max(0, start - offset);
    const to = Math.max(from, Math.min(page.items.length, end - offset));
    if (to > from) items.push(...page.items.slice(from, to));
    offset += page.items.length;
    cursor = page.next_cursor ?? undefined;
    if (offset >= end || cursor === undefined || page.items.length === 0) {
      break;
    }
  }

  return {
    items,
    page: { number: query.page, size: pageSize, total },
  };
}

export async function readHostMembersPage(
  listMembers: NonNullable<HostRoleAdapter["listMembers"]>,
  namespace: string,
  query: PeopleQuery,
  pageSize: number,
) {
  const filters = { role: query.role, q: query.q?.trim() || undefined };
  const start = (query.page - 1) * pageSize;
  const end = start + pageSize;
  const members: MemberPage["members"][number][] = [];
  let after: string | undefined;
  let offset = 0;

  do {
    const chunk = await listMembers(namespace, {
      filters,
      after,
      limit: maxPageLimit,
    });
    members.push(
      ...chunk.members.slice(Math.max(0, start - offset), end - offset),
    );
    offset += chunk.members.length;
    after = chunk.next;
  } while (offset < end && after !== undefined);

  const page = {
    number: query.page,
    size: pageSize,
    hasNext: offset > end || (offset === end && after !== undefined),
  };
  if (!members.length) return { items: [], page };

  const ids = members.map(({ personId }) => personId);
  const rows = await call(listPeople, {
    namespace,
    person_id: ids,
    limit: ids.length,
  });
  const people = new Map(rows.items.map((person) => [person.id, person]));
  const items = members.flatMap(({ personId, roleId }) => {
    const person = people.get(personId);
    return person ? [{ ...person, hostRoleId: roleId }] : [];
  });
  return { items, page };
}

export async function walkMembers(
  namespace: string,
  space: string,
  former: boolean,
): Promise<SpaceMemberGroup[]> {
  const items: SpaceMemberGroup[] = [];
  let cursor: string | undefined;
  do {
    const page = await call(listMembers, {
      namespace,
      space,
      limit: 100,
      cursor,
      ...(former ? { former: true } : {}),
    });
    items.push(...page.items);
    const next = page.next_cursor ?? undefined;
    if (next === cursor) break;
    cursor = next;
  } while (cursor);
  return items;
}
