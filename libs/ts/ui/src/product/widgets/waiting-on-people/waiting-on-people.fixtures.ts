import { waitingRequestSamples } from "../../story-data/request-examples";
import { invoiceRequest } from "../../story-data/work-examples";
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
export const storyWaitingOnPeopleOverviewInput = {
  records,
  reader,
  today,
  space: ops,
} satisfies WaitingOnPeopleProps;

export const storyWaitingOnPeopleWorstCase = {
  reader,
  today,
  records: [
    ...Object.values(waitingRequestSamples).map(
      ({ recipient, agent, spaceId, ...request }): WaitingOnPeopleRecord => ({
        ...request,
        recipient: storyPerson(recipient),
        agent: storyAgent(agent),
        space: storySpace(spaceId),
        ageMinutes: ageMinutes(request.age),
        canAct: recipient === world.me.name,
      }),
    ),
    {
      ...invoiceRequest,
      recipient: storyPerson(invoiceRequest.recipient),
      agent: storyAgent(invoiceRequest.agent),
      space: storySpace(invoiceRequest.spaceId),
    },
  ],
} satisfies WaitingOnPeopleProps;
