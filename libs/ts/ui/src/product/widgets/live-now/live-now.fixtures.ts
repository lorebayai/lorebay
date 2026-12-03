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
            { number: 1, label: "3 tasks ended" },
            { number: 2, label: "4 tasks ended" },
            { number: 3, label: "now · 1 failed" },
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

const longHeadline =
  "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?";

const worstTasks = [
  { title: "Überweisung an Müller GmbH", headline: "Sent 3 of 40" },
  { title: "請求書の確認", headline: "請求書を確認中" },
  { title: "Refunds batch 4", headline: "Matched 2 of 310 orders" },
  { title: "Crew launch preview v2", headline: "Drafting the kit" },
  { title: "Q4 close", headline: "Closing October" },
  { title: "EU FAQ", headline: "Translating 12 answers" },
  { title: "Hero images", headline: "Image 4 of 9" },
  { title: "Weekly close", headline: "Reconciling" },
];

export function storyLiveNowWorstCase(
  now = Date.now(),
): readonly LiveNowItem[] {
  return [
    {
      kind: "task",
      key: "T-99",
      title: "Reconciliation helper for EMEA, every vendor batch since October",
      spaceId: "ops",
      agent: namedAgent("Quill"),
      ...workTimes(now, 1),
      headline: longHeadline,
      viewers: ["Dana Brooks", "Miles Carter", "Priya Nair", "Alex Novak"].map(
        namedPerson,
      ),
    },
    ...worstTasks.map<LiveNowItem>((item, index) => ({
      ...item,
      kind: "task",
      key: `T-${String(80 + index)}`,
      spaceId: index === 0 ? "ops" : index === 3 ? "crew" : "research",
      agent: namedAgent(index % 2 ? "Tide" : "Harbor"),
      ...workTimes(now, 5 + index * 37),
    })),
  ];
}
