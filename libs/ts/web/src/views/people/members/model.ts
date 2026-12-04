import type { AgentIdentity } from "@lorebay/ui/at-work-now";
import type { Surface } from "../../../api/discovery";
import type { HostRole, MemberFilters, RoleChange } from "../../../host";
import { isReleased } from "../../../release";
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
  restrictedTo?: readonly RouteId[] | null;
  released?: ReadonlySet<Surface>;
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
}

export const formatCount = new Intl.NumberFormat("en-US");
const order = new Intl.Collator("en-US");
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

export function matchingMembers(
  records: readonly MemberRecord[],
  roles: readonly HostRole[],
  viewerId: string,
  filters: MembersFilters,
) {
  const query = filters.q?.trim().toLocaleLowerCase();
  const ranks = new Map(roles.map(({ id }, index) => [id, index]));
  const rank = (member: MemberRecord) =>
    ranks.get(memberRole(member, roles)) ?? roles.length;
  return records
    .filter(
      (member) =>
        Boolean(member.removed_at) === Boolean(filters.former) &&
        (!filters.role || memberRole(member, roles) === filters.role) &&
        (!query || member.name.toLocaleLowerCase().includes(query)),
    )
    .sort(
      (a, b) =>
        Number(b.id === viewerId) - Number(a.id === viewerId) ||
        rank(a) - rank(b) ||
        order.compare(a.name, b.name) ||
        order.compare(a.id, b.id),
    );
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

export function roleEffectLines(change: RoleChange) {
  return [
    ...change.preview.flatMap(({ space, from, to, lines }) => [
      `${space.name} · ${from} → ${to}`,
      ...lines,
    ]),
    ...change.hostLines,
  ];
}

export function peopleText(value: string) {
  return value.replace(
    /[\p{L}\p{N}_.%+\-]+@[\p{L}\p{N}.-]+\.[\p{L}]{2,}/gu,
    "[address hidden]",
  );
}
