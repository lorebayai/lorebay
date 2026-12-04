import {
  calendarNamesakeRequest,
  calendarTransferGoals,
  scenarioGoals,
} from "../../story-data/work-examples";
import { person, space, world } from "../../story-data/world";
import type { ThisWeekDeadline, ThisWeekProps } from "./this-week";

function spaceRef(id: string) {
  const entry = space(id);
  if (!entry)
    throw new Error(
      "The calendar example requires a sample space for each record.",
    );
  return { id: entry.id, name: entry.name };
}

function goal(
  {
    id,
    title,
    spaceId,
    owner,
  }: { id: string; title: string; spaceId: string; owner: string },
  due: string,
  health: Extract<ThisWeekDeadline, { kind: "goal" }>["health"],
): ThisWeekDeadline {
  return {
    id,
    kind: "goal",
    title,
    space: spaceRef(spaceId),
    due,
    health,
    owner,
  };
}

function calendarGoal(id: string) {
  const match = world.goals.find(({ key }) => key === id);
  if (!match) throw new Error("The week requires a sample goal.");
  return {
    id: match.key,
    title: match.name,
    spaceId: match.space,
    owner: match.owner,
  };
}

const today = "2026-11-21";
const reader = person(world.me.name);
if (!reader)
  throw new Error(
    "The calendar example requires a reader from the sample cast.",
  );

const request = world.requests.find(({ id }) => id === "r2");
if (!request)
  throw new Error(
    "The calendar example requires a sample request with a due time.",
  );

const refund: ThisWeekDeadline = {
  id: request.id,
  kind: "request",
  title: request.q,
  space: spaceRef(request.space),
  due: today,
  time: "17:00",
  asker: request.agent,
  recipient: { id: reader.id, name: reader.name },
};

export const storyThisWeekDeadlines = [
  refund,
  goal(calendarGoal("G-4"), "2026-11-23", "risk"),
  goal(calendarGoal("G-6"), "2026-11-25", "risk"),
  goal(calendarGoal("G-2"), "2026-11-27", "on"),
] satisfies readonly ThisWeekDeadline[];

export const storyThisWeekHome = {
  today,
  viewerId: reader.id,
  deadlines: storyThisWeekDeadlines,
  seeAll: { href: "/home/deadlines" },
} satisfies ThisWeekProps;

export const storyThisWeekInOps = {
  ...storyThisWeekHome,
  scopeIds: ["research"],
} satisfies ThisWeekProps;

export const storyThisWeekGallery = {
  ...storyThisWeekHome,
  size: "M",
} satisfies ThisWeekProps;

const runHealth = ["on", "risk", "off"] as const;
export const storyThisWeekWorstCase = [
  goal(scenarioGoals.emeaClose, "2026-11-18", "off"),
  goal(scenarioGoals.invoice, "2026-11-20", "off"),
  ...calendarTransferGoals.map((record, index) =>
    goal(
      record,
      `2026-11-${String(21 + (index % 7))}`,
      runHealth[index % runHealth.length] ?? "on",
    ),
  ),
] satisfies readonly ThisWeekDeadline[];

// These labels isolate and describe date geometry in the calendar story.
function boundary(
  title: string,
  spaceId: string,
  due: string,
  health: Extract<ThisWeekDeadline, { kind: "goal" }>["health"],
  owner: string,
) {
  return goal({ id: title, title, spaceId, owner }, due, health);
}

export const storyThisWeekBoundaries = [
  boundary("Past close", "ops", "2026-10-30", "off", "Dana Brooks"),
  {
    ...refund,
    id: "overdue-request",
    title: "Past request",
    due: "2026-10-30",
  },
  { ...refund, due: "2026-10-31" },
  {
    ...refund,
    ...calendarNamesakeRequest,
    space: spaceRef(calendarNamesakeRequest.spaceId),
    due: "2026-10-31",
  },
  ...Array.from({ length: 5 }, (_, index) =>
    boundary(
      `Payment batch ${String(index + 1)}`,
      "ops",
      "2026-10-31",
      "risk",
      "Dana Brooks",
    ),
  ),
  boundary(
    "Last day inside the window",
    "crew",
    "2026-11-06",
    "on",
    "Priya Nair",
  ),
  boundary(
    "First day outside the window",
    "research",
    "2026-11-07",
    "on",
    "Miles Carter",
  ),
  boundary(
    "Invalid calendar day",
    "research",
    "2026-10-32",
    "risk",
    "Miles Carter",
  ),
] satisfies readonly ThisWeekDeadline[];
