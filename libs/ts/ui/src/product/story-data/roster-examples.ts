import { scenarioAgents } from "./scenario-cast";
import { registryScenario } from "./registry";
import { reconciliationQuestion } from "./work-examples";
import { agent } from "./world";

function canonicalAgent(id: string) {
  const match = agent(id);
  if (!match) throw new Error("The roster requires a sample agent.");
  return { id: match.id, name: match.name, harness: match.harness };
}

const briar = registryScenario.rows.find(({ id }) => id === "briar");
if (!briar) throw new Error("The roster requires its sample registry agent.");

export const worstAgentRoster = [
  {
    ...scenarioAgents.emea,
    spaceIds: ["research"],
    status: { state: "idle" },
    requests: [
      {
        id: "emea-approval",
        kind: "Approval",
        question: "Überweisung an Müller GmbH",
        age: "9 d",
        ageMinutes: 12_960,
        figure: "$1,240,000.00",
      },
    ],
  },
  {
    id: "pixel",
    name: "Pixel",
    spaceIds: ["research"],
    harness: "Cursor",
    status: { state: "failed" },
    age: "3 h",
    update: "Couldn't match the brand colors",
  },
  {
    ...canonicalAgent("lark"),
    spaceIds: ["crew"],
    status: { state: "quiet" },
    age: "4 h",
  },
  {
    ...registryScenario.moss,
    spaceIds: ["research"],
    status: { state: "waiting", who: "Dana Brooks" },
    age: "1 d",
    update: "請求書の確認",
  },
  {
    ...briar,
    spaceIds: ["research"],
    status: { state: "blocked", who: "T-3" },
    age: "2 h",
  },
  {
    id: "juno",
    name: "Juno",
    spaceIds: ["research"],
    harness: "Claude Code",
    status: { state: "working" },
    age: "4 min",
    update: reconciliationQuestion,
  },
  {
    ...canonicalAgent("scout"),
    spaceIds: ["ops"],
    status: { state: "working" },
    age: "12 min",
    update: "EU FAQ drafted",
  },
  {
    id: "echo",
    name: "Echo",
    spaceIds: ["research"],
    harness: "Codex",
    status: { state: "idle" },
    age: "3 d",
  },
  {
    id: "tern",
    name: "Tern",
    spaceIds: ["research"],
    harness: "Devin",
    status: { state: "idle" },
    age: "9 d",
  },
] as const;
