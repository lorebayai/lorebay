import type { Translate } from "@lorebay/ui/messages";
import type { Tone } from "@lorebay/ui/space-list";
import type { Request } from "../../requests/request";

export const roles = ["Owner", "Admin", "Contributor", "Viewer"] as const;
export type SpaceRole = (typeof roles)[number];
export const withinCap = (role: SpaceRole, cap: SpaceRole) =>
  roles.indexOf(role) >= roles.indexOf(cap);
const roleNames: Readonly<Record<string, Parameters<Translate>[0]>> = {
  owner: "web.spaces.role.owner",
  admin: "web.spaces.role.admin",
  contributor: "web.spaces.role.contributor",
  viewer: "web.spaces.role.viewer",
};

/** A space role as a person reads it, by its wire value; an unknown one reads as itself. */
export function spaceRoleName(t: Translate, role: string) {
  const name = Object.hasOwn(roleNames, role) ? roleNames[role] : undefined;
  return name ? t(name) : role;
}
export type MemberTaskState =
  "planned" | "working" | "waiting" | "done" | "failed" | "canceled";

interface MemberTask {
  id: string;
  title: string;
  name?: string;
  href?: string;
  state?: MemberTaskState;
}
export interface RoleChoice {
  role: SpaceRole;
  disabled?: boolean;
}
export type SpaceAgentState = {
  kind:
    | "waiting_on_you"
    | "waiting_on_join"
    | "waiting_on_other"
    | "failed"
    | "quiet"
    | "blocked"
    | "working"
    | "idle";
  who?: string;
  label: string;
  tone: Tone;
  since?: string;
  requiresWork?: boolean;
};

export interface WaitingMemberItem {
  id: string;
  askerKind: "agent" | "person";
  askerId: string;
  question?: string;
  blocking?: boolean;
  name: string;
  harness?: string;
  tint?: 1 | 2 | 3;
  href: string;
  since?: string;
}

export interface RosterAgent {
  id: string;
  name: string;
  harness?: string;
  tint?: 1 | 2 | 3;
  role: SpaceRole;
  pending?: boolean;
  status: string;
  tone?: Tone;
  spaceState?: SpaceAgentState;
  href?: string;
  reason: string;
  joined?: string;
  left?: string;
  leftAt?: string;
  leftMonth?: string;
  task?: MemberTask;
  waiting?: Request;
  waitingFor?: string;
  join?: { id: string; title: string; description: string };
  /** Where the reader gives a waiting agent its OK; its row opens this. */
  okHref?: string;
  mayAnswer?: boolean;
  roleChoices?: readonly RoleChoice[];
}
export interface RosterPerson {
  id: string;
  username?: string;
  name: string;
  role: SpaceRole;
  joined: string;
  left?: string;
  leftAt?: string;
  leftMonth?: string;
  tasks?: readonly MemberTask[];
  passedRequests?: readonly MemberTask[];
  workSummary?: string;
  agents: readonly RosterAgent[];
  formerAgents?: readonly RosterAgent[];
  capReason?: string;
  /** The picker's line for a role limit; `capReason` is the shorter one on the row. */
  capNote?: string;
  roleChoices?: readonly RoleChoice[];
  lockReason?: string;
  mayRemove?: boolean;
  throughReach?: boolean;
}
/** An agent as the subject of the dialog that makes it a Viewer. */
export function agentAsMember(agent: RosterAgent): RosterPerson {
  const { id, name, role, roleChoices } = agent;
  return { id, name, role, roleChoices, joined: "", agents: [agent] };
}
export interface AddPersonCandidate {
  id: string;
  name: string;
  email: string;
  /** The highest role the server allows this person. */
  cap?: { role: SpaceRole; setBy: string };
}
export type MemberChange = { kind: "remove" | "viewer" | "leave"; id: string };
export type MemberDialog = MemberChange | { kind: "add" | "roles" };
