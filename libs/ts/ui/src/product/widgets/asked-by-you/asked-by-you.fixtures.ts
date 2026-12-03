import { agent, person, space, world } from "../../story-data/world";
import type { AskedByYouProps, AskedByYouRecord } from "./asked-by-you";

type WorldRequest =
  (typeof world.askedByElena)[number] | (typeof world.waitingOnOthers)[number];

function storyPerson(name: string): AskedByYouRecord["recipient"] {
  const entry = person(name);
  if (!entry)
    throw new Error(
      "The request example requires a person from the sample cast.",
    );
  return {
    kind: "person",
    id: entry.id,
    name: entry.name,
    initials: entry.initial,
  };
}

function storySpace(id: string) {
  const entry = space(id);
  if (!entry)
    throw new Error(
      "The request example requires a sample space for each request.",
    );
  return { id: entry.id, name: entry.name };
}

function storyAgent(
  name: string,
): Extract<AskedByYouRecord["asker"], { kind: "agent" }> {
  const entry = agent(name);
  if (!entry)
    throw new Error(
      "The request example requires a sample agent for agent-authored requests.",
    );
  const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
  return {
    kind: "agent",
    id: entry.id,
    name: entry.name,
    tone: tones[entry.tint],
    harness: entry.harness,
    sponsorId: storyPerson(entry.sponsor).id,
  };
}

function ageMinutes(age: string) {
  const [amount, unit] = age.split(" ");
  return Number(amount) * (unit === "d" ? 1440 : unit === "h" ? 60 : 1);
}

const reader = storyPerson(world.me.name);

function storyRecord(request: WorldRequest): AskedByYouRecord {
  const task =
    "task" in request
      ? world.tasks.find(({ key }) => key === request.task)
      : undefined;

  return {
    id: request.id,
    space: storySpace(request.space),
    kind: request.kind,
    recipient: storyPerson(request.who),
    asker: "agent" in request ? storyAgent(request.agent) : reader,
    question: request.q,
    age: request.age,
    ageMinutes: ageMinutes(request.age),
    target: task ? { key: task.key, label: task.title } : undefined,
  };
}

export const storyAskedByYouInput = {
  reader,
  records: [...world.askedByElena, ...world.waitingOnOthers].map(storyRecord),
} satisfies AskedByYouProps;

const longQuestion =
  "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?";

export const storyAskedByYouWorstCase = {
  reader,
  records: [
    {
      id: "long-approval",
      recipient: {
        kind: "person",
        id: "bartholomew",
        name: "Bartholomew Featherstonehaugh-Smythe",
        initials: "B",
      },
      asker: reader,
      space: storySpace("ops"),
      kind: "Approval",
      question: longQuestion,
      age: "9 d",
      ageMinutes: ageMinutes("9 d"),
    },
    {
      id: "muller-question",
      recipient: {
        kind: "person",
        id: "zoe",
        name: "Zoë Müller-Lüdenscheidt",
        initials: "Z",
      },
      asker: storyAgent("Harbor"),
      space: storySpace("research"),
      kind: "Question",
      question: "Überweisung an Müller GmbH · $1,240,000.00?",
      age: "3 d",
      ageMinutes: ageMinutes("3 d"),
    },
    {
      id: "invoice-review",
      recipient: storyPerson("Dana Brooks"),
      asker: reader,
      space: storySpace("crew"),
      kind: "Review",
      question: "請求書の確認",
      age: "4 min",
      ageMinutes: 4,
    },
  ],
} satisfies AskedByYouProps;
