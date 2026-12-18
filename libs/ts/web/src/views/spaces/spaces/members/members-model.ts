import type { Tone } from "@lorebay/ui/space-list";
import type { Request } from "../../requests/request";

export const roles = ["Owner", "Admin", "Contributor", "Viewer"] as const;
export type SpaceRole = (typeof roles)[number];
export const roleDescriptions: Readonly<Record<SpaceRole, string>> = {
  Owner: "Runs the space: settings, people, archive",
  Admin: "Manages people, settings and any content",
  Contributor: "Adds work; accepts others' results, not own",
  Viewer: "Reads only",
};
interface MemberTask {
  id: string;
  title: string;
  href?: string;
}
export interface RoleChoice {
  role: SpaceRole;
  disabled?: boolean;
}
export interface RosterAgent {
  id: string;
  name: string;
  harness?: string;
  tint?: 1 | 2 | 3;
  role: SpaceRole;
  status: string;
  tone?: Tone;
  reason: string;
  joined?: string;
  left?: string;
  task?: MemberTask;
  waiting?: Request;
  waitingFor?: string;
  join?: { id: string; title: string; description: string };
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
  tasks?: readonly MemberTask[];
  passedRequests?: readonly MemberTask[];
  workSummary?: string;
  agents: readonly RosterAgent[];
  formerAgents?: readonly RosterAgent[];
  capReason?: string;
  roleChoices?: readonly RoleChoice[];
  lockReason?: string;
  mayRemove?: boolean;
  throughReach?: boolean;
}
export interface AddPersonCandidate {
  id: string;
  name: string;
  email: string;
  capped?: boolean;
}
export type MemberChange = { kind: "remove" | "viewer" | "leave"; id: string };
export type MemberDialog = MemberChange | { kind: "add" | "roles" };
