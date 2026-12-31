import { person, world } from "@lorebay/ui/story-data";
import type { MemberOperation } from "../views/people/members/person-record-view";
import type {
  MemberRecord,
  RemovalImpact,
} from "../views/people/members/model";

export const manyAgents = Array.from(
  { length: 12 },
  (_, index): MemberRecord["sponsoredAgents"][number] => ({
    id: `many-${String(index)}`,
    name:
      index === 1
        ? "Invoice-reconciliation-eu-west-production"
        : (["Harbor", "Tide", "Quill", "Scout", "Relay", "Beacon"][index % 6] ??
            "Pilot") + (index > 5 ? ` ${String(index - 4)}` : ""),
    harness: index % 2 ? "codex" : "claude-code",
    vendor: index % 2 ? "Codex" : "Claude Code",
    tone: "tint-1",
  }),
);
export const manyEffects: RemovalImpact = {
  agents: manyAgents.map((agent, index) => ({
    agent,
    pursuits: index % 3,
    tasks: index === 1 ? 1204 : index % 4,
    plannedTasks: index % 2,
    taskRequests: index % 5 === 0 ? 2 : 0,
  })),
  tokens: 3,
  cliSignIns: 2,
  goals: Array.from({ length: 6 }, (_, index) => ({
    id: `many-goal-${String(index)}`,
    name:
      index === 0
        ? "Reconcile October refunds for Tidewater Print and three partner accounts"
        : `Partner follow-up ${String(index)}`,
    recipient: index % 2 ? "Elena Ortiz" : "Aleksandra Wiśniewska-Kowalczyk",
    recipientId: index % 2 ? "elena" : "aleksandra",
  })),
  requests: Array.from({ length: 4 }, (_, index) => ({
    id: `many-request-${String(index)}`,
    name: `Copy review ${String(index + 1)}`,
    recipient: "Elena Ortiz",
    recipientId: "elena",
  })),
  privateTasks: { tasks: 2, spaces: 1 },
  privateGoals: { goals: 1, spaces: 1 },
};
const manyOwners = ["elena", "jordan", "dana", "alex"].map((id) => {
  const owner = person(id);
  if (!owner) throw new Error(`Missing sample owner: ${id}`);
  return { id, name: owner.name, username: id };
});

export const fullDeparture = {
  ...manyEffects,
  agents: manyAgents.slice(0, 9).map((agent, index) => ({
    agent,
    tasks: index < 3 ? 4 : 3,
    taskRequests: index % 2,
  })),
  spaceOwners: manyOwners.flatMap((owner, index) =>
    world.spaces.map((space) => ({
      id: `${space.id}-${owner.id}`,
      name:
        index === 0
          ? space.name
          : `${space.name} · ${owner.name.split(" ")[0] ?? owner.name}`,
      owners: [owner],
      private: space.id === "research",
      gainingOwnerIds: space.id === "research" && index === 0 ? [owner.id] : [],
    })),
  ),
  privateTasks: undefined,
} satisfies RemovalImpact;

const heldBack = ({ name, role }: MemberRecord) =>
  role === "admin"
    ? `${name} is named a Server admin in this server's configuration; take ${name.split(" ")[0] ?? name} out of it first.`
    : "Rowanfield's people come from its Users file, so remove them there.";

export function sampleOperation(
  state: string,
  member: MemberRecord,
  impact: RemovalImpact,
): MemberOperation | undefined {
  const role = {
    kind: "role",
    from: member.role,
    to: member.role === "admin" ? "member" : "admin",
  } as const;
  const removal = { kind: "removal" } as const;
  const confirm = () => Promise.resolve({ refusal: heldBack(member) });
  switch (state) {
    case "role-saving":
      return { kind: "saving", intent: role };
    case "role-saved":
      return {
        kind: "done",
        intent: { ...role, from: role.to, to: role.from },
      };
    case "role-refused":
      return {
        kind: "outcome",
        intent: role,
        outcome: {
          kind: "refused",
          message: heldBack(member),
        },
      };
    case "role-unanswered":
      return {
        kind: "outcome",
        intent: role,
        outcome: { kind: "unknown" },
        sent: true,
      };
    case "removal-loading":
      return { kind: "loading", intent: removal };
    case "removal-canceled-only": {
      const firstAgent = impact.agents?.[0];
      return {
        kind: "removal",
        intent: removal,
        impact: {
          agents: firstAgent
            ? [
                {
                  agent: firstAgent.agent,
                  pursuits: 0,
                  tasks: 2,
                  plannedTasks: 0,
                  taskRequests: 0,
                },
              ]
            : [],
        },
        confirm,
      };
    }
    case "many-effects":
      return {
        kind: "removal",
        intent: removal,
        impact,
        confirm,
      };
    case "removal-refused":
      return {
        kind: "removal",
        intent: removal,
        impact,
        confirm,
        outcome: { kind: "refused", message: heldBack(member) },
      };
    case "removal-unanswered":
      return {
        kind: "removal",
        intent: removal,
        impact,
        confirm: () => Promise.reject(new Error("No answer came back.")),
        outcome: { kind: "unknown" },
      };
    case "removal-failed":
      return {
        kind: "outcome",
        intent: removal,
        outcome: {
          kind: "failed",
          message: "Couldn’t check what this removal changes.",
        },
      };
    default:
      return undefined;
  }
}
