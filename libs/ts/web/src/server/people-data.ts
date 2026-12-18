import "server-only";

import { host } from "@host";
import { cache } from "react";

import { listAgents } from "../api/agents";
import { listPeople, type Person } from "../api/people";
import { call } from "./caller";
import type {
  CoreOrgRole,
  MemberRecord,
  SponsoredAgent,
} from "../views/people/members/model";

export interface PeopleQuery {
  q?: string;
  role?: string;
  former?: boolean;
  page: number;
}

const maxPageLimit = 100;

const recognizedHarnesses = new Set([
  "claude-code",
  "claude",
  "claude-app",
  "codex",
  "codex cli",
  "chatgpt",
  "cursor",
  "gemini-cli",
  "gemini",
  "copilot-cli",
  "copilot",
]);

function isCoreRole(role: string | undefined): role is CoreOrgRole {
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
  const code = vendor.code?.trim().toLowerCase();
  return {
    id,
    name,
    vendor: vendor.name,
    ...(code && recognizedHarnesses.has(code) && vendor.code
      ? { harness: vendor.code }
      : {}),
  };
}

export function projectMember(
  person: Person,
  agentsBySponsor: ReadonlyMap<string, readonly SponsoredAgent[]>,
  hostRoleId?: string,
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
    ...(hostRoleId ? { hostRoleId } : {}),
    sponsoredAgents: person.removed_at
      ? []
      : [...(agentsBySponsor.get(person.id) ?? [])],
  };
}

export async function readAllPeople(
  namespace: string,
  options: {
    former?: boolean;
    find?: string;
    role?: CoreOrgRole;
    sort?: "name" | "role";
  } = {},
): Promise<Person[]> {
  const people: Person[] = [];
  let cursor: string | undefined;
  do {
    const page = await call(listPeople, {
      namespace,
      limit: maxPageLimit,
      cursor,
      former: options.former,
      find: options.find,
      role: options.role,
      sort: options.sort,
    });
    people.push(...page.items);
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return people;
}

export const readMemberByUsername = cache(
  async (namespace: string, username: string): Promise<Person | undefined> => {
    const active = await readAllPeople(namespace, { former: false });
    const found = active.find((person) => person.username === username);
    if (found) return found;
    const former = await readAllPeople(namespace, { former: true });
    return former.find((person) => person.username === username);
  },
);

export const readSponsoredAgents = cache(
  async (
    namespace: string,
    all: boolean,
  ): Promise<Map<string, SponsoredAgent[]>> => {
    const bySponsor = new Map<string, SponsoredAgent[]>();
    let cursor: string | undefined;
    do {
      const page = await call(listAgents, {
        namespace,
        limit: maxPageLimit,
        cursor,
        ...(all ? { all: true } : {}),
      });
      for (const agent of page.items) {
        if (agent.disconnected !== null) continue;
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
  items: Person[];
  hostRoles: Record<string, string>;
  page:
    | { number: number; size: number; total: number }
    | { number: number; size: number; hasNext: boolean };
};

export async function readPeoplePage(
  namespaceId: string,
  namespaceSlug: string,
  query: PeopleQuery,
  pageSize: number,
  extraPersonIds: readonly string[] = [],
): Promise<PeopleRosterPage> {
  const adapter = host.roleAdapter;
  if (!query.former && adapter?.listMembers) {
    let after: string | undefined;
    let current:
      | {
          readonly members: readonly {
            readonly personId: string;
            readonly roleId: string;
          }[];
          readonly next?: string;
        }
      | undefined;
    for (let index = 1; index <= query.page; index++) {
      current = await adapter.listMembers(namespaceId, {
        filters: { role: query.role, q: query.q },
        after,
        limit: pageSize,
      });
      after = current.next;
      if (index < query.page && after === undefined) {
        current = { members: [], next: undefined };
        break;
      }
    }
    const entries = current?.members ?? [];
    const hostRoles: Record<string, string> = {};
    for (const entry of entries) hostRoles[entry.personId] = entry.roleId;
    const ids = entries.map(({ personId }) => personId);
    const peopleById = new Map<string, Person>();
    if (ids.length > 0) {
      const page = await call(listPeople, {
        namespace: namespaceSlug,
        limit: Math.min(maxPageLimit, ids.length),
        person_id: ids,
      });
      for (const person of page.items) peopleById.set(person.id, person);
    }
    const missingExtraIds = extraPersonIds.filter(
      (id) => !Object.hasOwn(hostRoles, id),
    );
    if (missingExtraIds.length > 0) {
      Object.assign(
        hostRoles,
        await adapter.readRoles(namespaceId, missingExtraIds),
      );
    }
    return {
      items: ids.flatMap((id) => {
        const person = peopleById.get(id);
        return person ? [person] : [];
      }),
      hostRoles,
      page: {
        number: query.page,
        size: pageSize,
        hasNext: current?.next !== undefined,
      },
    };
  }

  if (query.role && !isCoreRole(query.role)) {
    const hostRoles =
      adapter && extraPersonIds.length > 0
        ? await adapter.readRoles(namespaceId, [...extraPersonIds])
        : {};
    return {
      items: [],
      hostRoles,
      page: { number: query.page, size: pageSize, total: 0 },
    };
  }

  const coreRole =
    query.role && isCoreRole(query.role) ? query.role : undefined;
  let cursor: string | undefined;
  let total = 0;
  let items: Person[] = [];
  for (let index = 1; index <= query.page; index++) {
    const page = await call(listPeople, {
      namespace: namespaceSlug,
      limit: pageSize,
      cursor,
      former: query.former,
      find: query.q,
      role: coreRole,
      sort: "role",
    });
    total = page.total;
    if (index === query.page) {
      items = page.items;
      break;
    }
    cursor = page.next_cursor ?? undefined;
    if (
      cursor === undefined ||
      query.page > Math.max(1, Math.ceil(total / pageSize))
    ) {
      items = [];
      break;
    }
  }

  const idsToRead = [
    ...new Set([
      ...items.filter(({ removed_at }) => !removed_at).map(({ id }) => id),
      ...extraPersonIds,
    ]),
  ];
  const hostRoles =
    !query.former && adapter && idsToRead.length > 0
      ? await adapter.readRoles(namespaceId, idsToRead)
      : {};
  return {
    items,
    hostRoles,
    page: { number: query.page, size: pageSize, total },
  };
}
