import type { WebMessageKey } from "../../../../messages";
import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { AgentIdentity } from "@lorebay/ui/at-work-now";
import type { RoleChangeImpact } from "@lorebay/ui/role-picker";
import { isReleased } from "../../../capabilities";
import type { HostRole, MemberFilters, RoleChange } from "../../../host";
import { routePath, routes, type RouteId } from "../../../routes";
import type { MouseEvent } from "react";
import type { NamedDepartureWork } from "../../../api/accounts";

export type PeopleNamespace = { id: string; slug: string; name: string };
export type CoreOrgRole = "admin" | "member";
export type SponsoredAgent = AgentIdentity & { id: string; vendor?: string };

/** A Core person record with the role and sponsored agent details the caller resolved. */
export interface MemberRecord {
  id: string;
  username: string;
  name: string;
  role: CoreOrgRole;
  added_at: string;
  removed_at: string | null;
  left: boolean | null;
  agents: number;
  photo: string | null;
  hostRoleId?: string;
  sponsoredAgents: readonly SponsoredAgent[];
}

export type MemberSort = "name" | "role";
export type MembersFilters = MemberFilters & {
  former?: boolean;
  sort?: MemberSort;
};
export type MemberTarget = {
  readonly namespaceId: string;
  readonly personId: string;
};
export type MemberMessage = {
  messageKey?: WebMessageKey;
  values?: Readonly<Record<string, string>>;
};
export type MemberRefusal = MemberMessage & { refusal: string };
export type MemberWrite = { outcome: "done" } | MemberRefusal;
export type MembersAvailability = "ready" | "loading" | "failed" | "stale";

export interface PeopleNavigation {
  webBase?: string;
  restrictedTo?: readonly string[] | null;
  released: ReadonlySet<string>;
  onNavigate?: (href: string) => void;
}

export interface RemovalImpact {
  /** The server's own Access line, when present. */
  access?: string;
  agents?: readonly {
    agent: SponsoredAgent;
    pursuits?: number;
    tasks?: number;
    plannedTasks?: number;
    taskRequests?: number;
    canceledTasks?: readonly NamedDepartureWork[];
    returnedTasks?: readonly NamedDepartureWork[];
    releasedGoals?: readonly NamedDepartureWork[];
    withdrawnRequests?: readonly NamedDepartureWork[];
  }[];
  tokens?: number;
  cliSignIns?: number;
  webhooks?: number;
  goals?: readonly {
    id: string;
    name: string;
    spaceId?: string;
    spaceSlug?: string | null;
    spaceName?: string;
    key?: string;
    recipient: string;
    recipientId?: string | null;
    recipientUsername?: string;
  }[];
  requests?: readonly {
    id: string;
    spaceId?: string;
    spaceSlug?: string | null;
    name: string;
    count?: number;
    recipient: string | null;
    recipientId: string | null;
    recipientUsername?: string;
  }[];
  withdrawnRequests?: readonly {
    id: string;
    spaceName?: string;
    count: number;
    requests?: readonly NamedDepartureWork[];
  }[];
  privateTasks?: {
    tasks: number;
    plannedTasks?: number;
    taskRequests?: number;
    pursuits?: number;
    spaces: number;
  };
  privateGoals?: { goals: number; spaces: number };
  privateRequests?: { requests: number; unassigned?: number; spaces: number };
  spaceOwners?: readonly {
    id: string;
    name: string;
    spaceSlug?: string | null;
    owners: readonly { id: string; name: string; username?: string }[];
    private?: boolean;
    gainsAccess?: boolean;
    gainingOwnerIds?: readonly string[];
  }[];
  privateSpaceOwners?: {
    spaces: number;
    yours: number;
    accessForYou?: number;
    accessForOthers?: number;
  };
  hostLines?: readonly string[];
  /** The server's words when its own rule already holds the removal back. */
  refusal?: string;
  refusalCode?: string;
}

export function memberDate(value: string, format: Formats) {
  const time = Date.parse(value);
  return Number.isFinite(time)
    ? format.dateTime(time, { month: "short", day: "numeric", year: "numeric" })
    : "—";
}

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

export function initials(name: string, limit = 2) {
  const trimmed = name.trim();
  const words = /^[\p{Script=Latin}\p{M}\s.’'-]+$/u.test(trimmed)
    ? trimmed.split(/\s+/u)
    : [trimmed];
  return words
    .slice(0, limit)
    .map(
      (word) =>
        graphemes.segment(word)[Symbol.iterator]().next().value?.segment ?? "",
    )
    .join("")
    .toUpperCase();
}

export function memberRole(member: MemberRecord, roles: readonly HostRole[]) {
  return roles.some(({ id }) => id === member.hostRoleId)
    ? (member.hostRoleId ?? member.role)
    : member.role;
}

export function peopleHref(
  route: RouteId,
  params: Record<string, string>,
  { webBase = "", restrictedTo, released }: PeopleNavigation,
) {
  if (
    (restrictedTo && !restrictedTo.includes(route)) ||
    !isReleased(routes[route].surface, released)
  )
    return undefined;
  return webBase.replace(/\/+$/u, "") + routePath(route, params);
}

export function memberHref(
  namespace: string,
  member: Pick<MemberRecord, "id" | "username">,
  navigation: PeopleNavigation,
) {
  const href = peopleHref(
    "member",
    { namespace, username: member.username },
    navigation,
  );
  return href && `${href}?${new URLSearchParams({ person: member.id })}`;
}

export function followPeopleLink(
  event: MouseEvent,
  href: string,
  navigate: PeopleNavigation["onNavigate"],
) {
  if (
    !navigate ||
    event.defaultPrevented ||
    event.button !== 0 ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey
  )
    return;
  event.preventDefault();
  navigate(href);
}

const spaceRoleRank: Readonly<Record<string, number>> = {
  viewer: 0,
  contributor: 1,
  admin: 2,
  owner: 3,
};

export function spaceRoleDirection(
  from: string,
  to: string,
): "lowered" | "raised" | "same" {
  const before = spaceRoleRank[from.toLowerCase()];
  const after = spaceRoleRank[to.toLowerCase()];
  if (before === undefined || after === undefined || before === after)
    return "same";
  return after < before ? "lowered" : "raised";
}

export function roleChangeDirections(change: RoleChange) {
  let lowered = false;
  let stopsAgents = false;
  let raised = false;
  for (const effect of change.preview) {
    if (effect.kind === "space") {
      const direction = spaceRoleDirection(effect.from, effect.to);
      if (direction === "lowered") {
        lowered = true;
        if (effect.to.toLowerCase() === "viewer") stopsAgents = true;
      } else if (direction === "raised") {
        raised = true;
      }
    } else if (effect.direction === "raised") {
      raised = true;
    } else {
      lowered = true;
      stopsAgents = true;
    }
  }
  return { lowered, stopsAgents, raised };
}

export function roleImpact(
  member: MemberRecord,
  change: RoleChange,
): RoleChangeImpact {
  if (!roleChangeDirections(change).stopsAgents)
    return { agents: [], passes: "Nothing" };
  const agents = member.sponsoredAgents.map(({ name, harness, tone }) => ({
    name,
    harness,
    tone,
  }));
  return {
    agents,
    moreAgents: Math.max(0, member.agents - agents.length),
    passes: "Nothing",
  };
}

export function peopleText(t: Translate, value: string) {
  const hidden = t("web.people.roleChange.addressHidden");
  // Address tokens may contain punctuation, including colons and brackets.
  return value.replace(
    /"(?:[^"\\\r\n]|\\[^\r\n])*"@[^\s]+|[^\s@]+@[^\s]+/gu,
    (address) =>
      address.replace(
        /^([(<{“‘]*).+?([)>}”’.,!?;:]*)$/u,
        (_, before: string, after: string) => before + hidden + after,
      ),
  );
}
