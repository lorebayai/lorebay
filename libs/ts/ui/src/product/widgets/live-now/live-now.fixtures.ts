import {
  reconciliationQuestion,
  reconciliationWork,
  activeTaskSamples,
} from "../../story-data/work-examples";
import { agent, person, world } from "../../story-data/world";
import type { LiveNowAgent, LiveNowItem, LiveNowProps } from "./live-now";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const minute = 60_000;

function required<T>(record: T | undefined): T {
  if (!record)
    throw new Error(
      "Live activity requires a sample record for each reference.",
    );
  return record;
}

function namedPerson(name: string) {
  return required(person(name));
}

function namedAgent(name: string): LiveNowAgent {
  const { harness, tint, sponsor } = required(agent(name));
  return { name, harness, tone: tones[tint], sponsor: namedPerson(sponsor) };
}

function task(key: string) {
  return required(world.tasks.find((item) => item.key === key));
}

function past(now: number, minutes: number) {
  return now - minutes * minute;
}

function workTimes(now: number, minutes: number) {
  return { startedAt: past(now, minutes), reportedAt: past(now, minutes) };
}

export function storyLiveNowInput(
  now = Date.now(),
): Pick<LiveNowProps, "items" | "viewer"> {
  const { id, name } = namedPerson(world.me.name);
  const viewer = { id, name };
  const goal = required(world.goals.find(({ name }) => name === "Crew launch"));
  const refund = task("T-41");
  const faq = task("T-19");
  const schedule = task("T-22");
  const macros = task("T-46");
  const request = required(
    world.requests.find((item) => "task" in item && item.task === refund.key),
  );

  return {
    viewer,
    items: [
      {
        kind: "task",
        key: refund.key,
        title: refund.title,
        spaceId: refund.space,
        agent: namedAgent(refund.agent),
        ...workTimes(now, 4),
        headline: refund.now,
        request: { id: request.id, question: request.q, recipient: viewer },
        viewers: [namedPerson("Dana Brooks")],
      },
      {
        kind: "goal",
        key: goal.key,
        title: goal.name,
        spaceId: goal.space,
        agent: namedAgent(goal.agent),
        ...workTimes(now, 20),
        headline: faq.now,
        viewers: [namedPerson("Miles Carter")],
        tally: {
          chapters: [
            { number: 1, label: "Reviewed the plan sheet", tasksEnded: 3 },
            { number: 2, label: "Updated the launch copy", tasksEnded: 4 },
            { number: 3, label: "Checking the launch checklist" },
          ],
          counts: { done: 7, failed: 1, working: 2 },
          checks: goal.checks,
        },
        tasks: [
          {
            key: faq.key,
            title: faq.title,
            headline: faq.now,
            reportedAt: past(now, 20),
          },
          {
            key: schedule.key,
            title: schedule.title,
            waitingOn: viewer,
            reportedAt: past(now, 180),
          },
        ],
      },
      {
        kind: "quiet",
        key: macros.key,
        title: macros.title,
        spaceId: macros.space,
        agent: namedAgent(macros.agent),
        ...workTimes(now, 360),
      },
    ],
  };
}

export function storyLiveNowWorstCase(
  now = Date.now(),
): readonly LiveNowItem[] {
  return [
    {
      kind: "task",
      key: reconciliationWork.live.id,
      title: reconciliationWork.live.title,
      spaceId: reconciliationWork.live.spaceId,
      agent: namedAgent(reconciliationWork.live.agent),
      ...workTimes(now, 1),
      headline: reconciliationQuestion,
      viewers: ["Dana Brooks", "Miles Carter", "Priya Nair", "Alex Novak"].map(
        namedPerson,
      ),
    },
    ...activeTaskSamples.map<LiveNowItem>(({ agent, ...task }, index) => ({
      ...task,
      kind: "task",
      agent: namedAgent(agent),
      ...workTimes(now, 5 + index * 37),
    })),
  ];
}
