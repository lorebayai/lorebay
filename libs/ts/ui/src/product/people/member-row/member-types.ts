import type { ReactNode } from "react";
import type { MemberRoleOption, RoleChangeImpact } from "../role-picker";

export type MemberRemovalImpact = Omit<RoleChangeImpact, "agents"> & {
  agents: readonly (RoleChangeImpact["agents"][number] & { stops: string })[];
  possessive?: string;
};

export type Member = {
  id: string;
  name: string;
  email?: string;
  role: string;
  agents: number;
  joined: string;
  left?: string;
  impact: MemberRemovalImpact;
  roleLock?: string;
};

export type MemberRemoval = "remove" | "leave";
export type MemberRosterVariant = "table" | "phone";

export type MemberRosterProps = {
  organizationId: string;
  organization: string;
  viewerId: string;
  canManage: boolean;
  roles: readonly MemberRoleOption[];
  members: readonly Member[];
  header?: ReactNode;
  rowEnd?: (member: Member) => ReactNode;
  footer?: ReactNode;
  impactFor?: (roleId: string) => RoleChangeImpact | undefined;
  total: number;
  variant?: MemberRosterVariant;
  initialSearch?: string;
  settingsHref?: string;
  allMembersHref: string;
  phoneLinks?: { inboxHref: string; requests: number };
  onRoleChange?: (id: string, role: string) => void;
  onRemove?: (id: string, kind: MemberRemoval) => void;
};

/** Effects delayed by popup transitions carry the role the person saw. */
export type MemberTarget = Pick<Member, "id" | "role">;

export function mayManage(
  props: { canManage: boolean },
  member: Pick<Member, "roleLock">,
): boolean {
  return props.canManage && !member.roleLock;
}

export function resolveMember(props: MemberRosterProps, target: MemberTarget) {
  return props.members.find(
    (member) => member.id === target.id && member.role === target.role,
  );
}

export function memberPerson(
  props: Pick<MemberRosterProps, "organization" | "viewerId">,
  member: Member,
) {
  return {
    id: member.id,
    name: member.name,
    organization: props.organization,
    current: member.role,
    self: member.id === props.viewerId,
  };
}

export const memberNumber = new Intl.NumberFormat("en-US");
