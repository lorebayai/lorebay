import type { AgentIdentity } from "@lorebay/ui/at-work-now";
import type { RoleChangeImpact } from "@lorebay/ui/role-picker";
import { isReleased } from "../../../capabilities";
import type { HostRole, MemberFilters, RoleChange } from "../../../host";
import { routePath, routes, type RouteId } from "../../../routes";
import type { MouseEvent } from "react";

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

export type MembersFilters = MemberFilters & { former?: boolean };
export type MemberTarget = {
  readonly namespaceId: string;
  readonly personId: string;
};
export type MemberWrite = { outcome: "done" } | { refusal: string };
export type MembersAvailability = "ready" | "loading" | "failed" | "stale";

export interface PeopleNavigation {
  webBase?: string;
  restrictedTo?: readonly string[] | null;
  released: ReadonlySet<string>;
  onNavigate?: (href: string) => void;
}

export interface RemovalImpact {
  agents?: readonly {
    agent: SponsoredAgent;
    pursuits?: number;
    tasks?: number;
    plannedTasks?: number;
    taskRequests?: number;
  }[];
  tokens?: number;
  cliSignIns?: number;
  webhooks?: number;
  goals?: readonly { id: string; name: string; recipient: string }[];
  requests?: readonly { id: string; name: string; recipient: string }[];
  privateTasks?: { tasks: number; spaces: number };
  privateGoals?: { goals: number; spaces: number };
  privateRequests?: { requests: number; spaces: number };
  hostLines?: readonly string[];
  /** The server's words when its own rule already holds the removal back. */
  refusal?: string;
}

export const formatCount = new Intl.NumberFormat("en-US");
const date = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
  timeZone: "UTC",
});

export function counted(
  amount: number,
  singular: string,
  plural = `${singular}s`,
) {
  return `${formatCount.format(amount)} ${amount === 1 ? singular : plural}`;
}

export function memberDate(value: string) {
  const time = Date.parse(value);
  return Number.isFinite(time) ? date.format(time) : "—";
}

export function initials(name: string) {
  return name
    .trim()
    .split(/\s+/u)
    .slice(0, 2)
    .map((part) => Array.from(part)[0])
    .join("");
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

export function roleImpact(
  member: MemberRecord,
  change: RoleChange,
): RoleChangeImpact {
  if (!change.preview.length) return { agents: [], passes: "Nothing" };
  const agents = member.sponsoredAgents.map(({ name, harness, tone }) => ({
    name: peopleText(name),
    harness,
    tone,
  }));
  return {
    agents,
    moreAgents: Math.max(0, member.agents - agents.length),
    passes: "Nothing",
  };
}

export function peopleText(value: string) {
  // Address tokens may contain punctuation, including colons and brackets.
  return value.replace(
    /"(?:[^"\\\r\n]|\\[^\r\n])*"@[^\s]+|[^\s@]+@[^\s]+/gu,
    (address) =>
      address.replace(
        /^([(<{“‘]*).+?([)>}”’.,!?;:]*)$/u,
        "$1[address hidden]$2",
      ),
  );
}
