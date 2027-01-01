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
const manyOwners = ["elena", "jordan", "aleksandra", "dana", "alex"].map(
  (id) => {
    const owner =
      person(id) ??
      (id === world.worstCase.long.id ? world.worstCase.long : undefined);
    if (!owner) throw new Error(`Missing sample owner: ${id}`);
    return { id, name: owner.name, username: id, photo: person(id)?.photo };
  },
);

const departureTitles = [
  "Draft the launch email",
  "Check October refunds",
  "Compare three van suppliers",
  ...world.tasks.map((task) => task.title),
] as const;

export const departureTasks = Array.from({ length: 30 }, (_, index) => ({
  id: `departure-task-${String(index + 1)}`,
  space_id: "crew-launch",
  space_slug: "crew-launch",
  key: `T-${String(index + 1)}`,
  title: departureTitles[index % departureTitles.length] ?? departureTitles[0],
}));

export const fullDeparture = {
  ...manyEffects,
  agents: manyAgents.slice(0, 9).map((agent, index) => ({
    agent,
    tasks: index < 3 ? 4 : 3,
    canceledTasks: departureTasks.slice(
      index < 3 ? index * 4 : 12 + (index - 3) * 3,
      index < 3 ? (index + 1) * 4 : 12 + (index - 2) * 3,
    ),
    pursuits: index < 4 ? 1 : 0,
  })),
  goals: world.goals
    .filter(({ space }) => space === "crew")
    .map(({ id, key, name, space }) => ({
      id,
      name,
      key,
      spaceId: space,
      spaceSlug: space,
      recipient: "Aleksandra Wiśniewska-Kowalczyk",
      recipientId: "aleksandra",
    })),
  requests: undefined,
  spaceOwners: [
    {
      id: "launch",
      name: "Crew launch",
      spaceSlug: "crew-launch",
      owners: manyOwners.slice(0, 1),
    },
    {
      id: "research",
      name: "Customer research",
      spaceSlug: "research",
      owners: manyOwners.slice(1, 2),
      private: true,
      gainingOwnerIds: ["jordan"],
    },
    {
      id: "review",
      name: "Salary review",
      spaceSlug: "salary-review",
      owners: manyOwners.slice(2, 3),
      private: true,
      gainingOwnerIds: ["aleksandra"],
    },
    {
      id: "handbook",
      name: "Partner handbook",
      spaceSlug: "partner-handbook",
      owners: manyOwners.slice(2, 5),
    },
  ],
  privateTasks: undefined,
  privateGoals: undefined,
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
    case "removal-named-withdrawal":
      return {
        kind: "removal",
        intent: removal,
        impact: {
          agents: manyAgents.slice(0, 1).map((agent) => ({
            agent,
            tasks: 3,
            canceledTasks: departureTasks.slice(0, 3),
            taskRequests: 1,
            withdrawnRequests: world.requests
              .filter(({ id }) => id === "r3")
              .map(({ id, q, space }) => ({
                id,
                title: q,
                key: id,
                space_id: space,
                space_slug: space,
              })),
          })),
        },
        confirm,
      };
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
    case "removal-private-withdrawal":
      return {
        kind: "removal",
        intent: removal,
        impact: {
          agents: manyAgents.slice(0, 1).map((agent) => ({
            agent,
            tasks: 1,
            canceledTasks: departureTasks.slice(0, 1),
          })),
          privateTasks: { tasks: 0, taskRequests: 1, spaces: 1 },
        },
        confirm,
      };
    case "many-effects":
      return {
        kind: "removal",
        intent: removal,
        impact,
        confirm,
      };
    case "removal-working":
    case "removal-changed":
    case "removal-zero":
    case "removal-outside":
    case "removal-standard":
    case "removal-large":
      return {
        kind: "removal",
        intent: removal,
        impact:
          state === "removal-outside"
            ? { refusalCode: "person.users_file" }
            : state === "removal-zero"
              ? {}
              : state === "removal-large"
                ? manyEffects
                : state === "removal-standard"
                  ? {
                      agents: manyAgents.slice(0, 1).map((agent) => ({
                        agent,
                        tasks: 2,
                        plannedTasks: 1,
                        canceledTasks: departureTasks.slice(0, 2),
                      })),
                      spaceOwners: fullDeparture.spaceOwners
                        .slice(1, 2)
                        .map((space) => ({
                          ...space,
                          private: false,
                          gainingOwnerIds: [],
                        })),
                    }
                  : fullDeparture,
        confirm,
        previewChanged: state === "removal-changed",
        outcome: state === "removal-working" ? { kind: "pending" } : undefined,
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
