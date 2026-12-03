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
  title: string,
  spaceId: string,
  due: string,
  health: Extract<ThisWeekDeadline, { kind: "goal" }>["health"],
  owner: string,
): ThisWeekDeadline {
  return {
    id: `${spaceId}/${title}`,
    kind: "goal",
    title,
    space: spaceRef(spaceId),
    due,
    health,
    owner: person(owner)?.name ?? owner,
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
  goal("Pricing review", "crew", "2026-11-23", "risk", "Priya Nair"),
  goal("Vendor payments batch", "ops", "2026-11-25", "risk", "Dana Brooks"),
  goal(
    "Q4 customer stories due",
    "research",
    "2026-11-27",
    "on",
    "Miles Carter",
  ),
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
  goal(
    "Quarterly EMEA reconciliation and vendor master data cleanup for the Rotterdam office",
    "ops",
    "2026-11-18",
    "off",
    "Bartholomew Featherstonehaugh-Smythe",
  ),
  goal("請求書の確認", "crew", "2026-11-20", "off", "Priya Nair"),
  ...Array.from({ length: 9 }, (_, index) =>
    goal(
      `Überweisung ${String(index + 1)} an Müller GmbH`,
      "ops",
      `2026-11-${String(21 + (index % 7))}`,
      runHealth[index % runHealth.length] ?? "on",
      "Dana Brooks",
    ),
  ),
] satisfies readonly ThisWeekDeadline[];

export const storyThisWeekBoundaries = [
  goal("Past close", "ops", "2026-10-30", "off", "Dana Brooks"),
  {
    ...refund,
    id: "overdue-request",
    title: "Past request",
    due: "2026-10-30",
  },
  { ...refund, due: "2026-10-31" },
  {
    ...refund,
    id: "namesake-request",
    title: "Confirm the vendor details?",
    due: "2026-10-31",
    recipient: { id: "elena-namesake", name: ` ${reader.name} ` },
  },
  ...Array.from({ length: 5 }, (_, index) =>
    goal(
      `Payment batch ${String(index + 1)}`,
      "ops",
      "2026-10-31",
      "risk",
      "Dana Brooks",
    ),
  ),
  goal("Last day inside the window", "crew", "2026-11-06", "on", "Priya Nair"),
  goal(
    "First day outside the window",
    "research",
    "2026-11-07",
    "on",
    "Miles Carter",
  ),
  goal(
    "Invalid calendar day",
    "research",
    "2026-10-32",
    "risk",
    "Miles Carter",
  ),
] satisfies readonly ThisWeekDeadline[];
