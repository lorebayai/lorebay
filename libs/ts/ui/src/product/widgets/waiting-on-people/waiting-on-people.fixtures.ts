import { agent, person, space, world } from "../../story-data/world";
import type {
  WaitingOnPeopleProps,
  WaitingOnPeopleRecord,
} from "./waiting-on-people";

type WorldRequest =
  (typeof world.requests)[number] | (typeof world.waitingOnOthers)[number];

function storyPerson(name: string) {
  const entry = person(name);
  if (!entry)
    throw new Error("The waiting example requires a named recipient.");
  return { id: entry.id, name: entry.name, initials: entry.initial };
}

function storySpace(id: string) {
  const entry = space(id);
  if (!entry)
    throw new Error(
      "The waiting example requires a sample space for each request.",
    );
  return { id: entry.id, name: entry.name };
}

function storyAgent(name: string): WaitingOnPeopleRecord["agent"] {
  const entry = agent(name);
  const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
  return entry
    ? {
        name,
        tone: tones[entry.tint],
        harness: entry.harness,
        sponsor: entry.sponsor,
      }
    : { name };
}

function ageMinutes(age: string) {
  const [amount, unit] = age.split(" ");
  return Number(amount) * (unit === "d" ? 1440 : unit === "h" ? 60 : 1);
}

const reader = storyPerson(world.me.name);
const today = "2026-11-21";

function storyRecord(request: WorldRequest): WaitingOnPeopleRecord {
  const task =
    "task" in request
      ? world.tasks.find(({ key }) => key === request.task)
      : undefined;
  const target = task
    ? { key: task.key, label: task.title }
    : "goal" in request && request.goal
      ? { label: request.goal }
      : undefined;
  const recipient = "who" in request ? storyPerson(request.who) : reader;

  return {
    id: request.id,
    space: storySpace(request.space),
    kind: request.kind,
    recipient,
    agent: storyAgent(request.agent),
    question: request.q,
    age: request.age,
    ageMinutes: ageMinutes(request.age),
    blocking: request.blocking,
    target,
    canAct: recipient.id === reader.id,
  };
}

const records = [...world.requests, ...world.waitingOnOthers].map(storyRecord);
const ops = storySpace("research");
const finance = storySpace("ops");
export const storyWaitingOnPeopleOverviewInput = {
  records,
  reader,
  today,
  space: ops,
} satisfies WaitingOnPeopleProps;

const longQuestion =
  "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?";

export const storyWaitingOnPeopleWorstCase = {
  reader,
  today,
  records: [
    {
      id: "long-question",
      recipient: storyPerson("Priya Nair"),
      agent: storyAgent("Reconciliation helper for EMEA"),
      space: finance,
      kind: "Question",
      question: longQuestion,
      age: "9 d",
      ageMinutes: ageMinutes("9 d"),
      blocking: true,
    },
    {
      id: "muller-approval",
      recipient: reader,
      agent: storyAgent("Scout"),
      space: finance,
      kind: "Approval",
      question: "Überweisung an Müller GmbH · $1,240,000.00",
      age: "3 d",
      ageMinutes: ageMinutes("3 d"),
      canAct: true,
    },
    {
      id: "invoice-review",
      recipient: storyPerson("Dana Brooks"),
      agent: storyAgent("Quill"),
      space: storySpace("crew"),
      kind: "Review",
      question: "請求書の確認",
      age: "4 min",
      ageMinutes: 4,
    },
  ],
} satisfies WaitingOnPeopleProps;
