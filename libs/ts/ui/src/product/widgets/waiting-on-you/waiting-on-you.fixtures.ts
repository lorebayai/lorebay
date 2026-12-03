import {
  ownAnswer,
  storyRequest,
} from "../../requests/request-row/request-row.fixtures";
import { space, world } from "../../story-data/world";
import type { WaitingOnYouProps, WaitingOnYouRecord } from "./waiting-on-you";

function ageMinutes(age: string) {
  const [amount, unit] = age.split(" ");
  return Number(amount) * (unit === "d" ? 1440 : unit === "h" ? 60 : 1);
}

const records = world.requests.map((record): WaitingOnYouRecord => {
  const { data, options } = storyRequest(record.id);
  const location = space(record.space);
  if (!location) throw new Error("A waiting request needs a sample space.");
  const base = {
    id: record.id,
    space: { id: location.id, name: location.name },
    ageMinutes: ageMinutes(record.age),
  };
  const { kind } = data;
  return kind === "Question"
    ? {
        ...base,
        request: { ...data, kind },
        options: options
          .filter((label) => label !== ownAnswer)
          .map((label) => ({ id: label, label })),
      }
    : { ...base, request: { ...data, kind } };
});

export const storyWaitingOnYouInput = {
  records: records.sort(
    (a, b) =>
      Number(b.request.blocking ?? false) - Number(a.request.blocking ?? false),
  ),
  seeAll: { href: "/inbox" },
} satisfies Pick<WaitingOnYouProps, "records" | "seeAll">;

const finance = { id: "ops", name: space("ops")?.name ?? "Ops & support" };
const pricing = { id: "crew", name: space("crew")?.name ?? "Crew launch" };
const longQuestion =
  "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?";

export const storyWaitingOnYouWorstCase = {
  records: [
    {
      id: "w1",
      space: finance,
      ageMinutes: ageMinutes("9 d"),
      request: {
        kind: "Question",
        asker: { name: "Reconciliation helper for EMEA" },
        question: longQuestion,
        figure: "$1,240,000.00",
        age: "9 d",
        blocking: true,
      },
      options: [
        { id: "pay", label: "Pay all" },
        { id: "hold", label: "Hold" },
      ],
    },
    {
      id: "w2",
      space: finance,
      ageMinutes: ageMinutes("1 d"),
      request: {
        ...storyRequest("r1").data,
        kind: "Approval",
        question: "Überweisung an Müller GmbH",
        figure: "$41.20",
        age: "1 d",
      },
    },
    {
      id: "w3",
      space: pricing,
      ageMinutes: ageMinutes("4 min"),
      request: {
        ...storyRequest("r3").data,
        kind: "Review",
        question: "請求書の確認",
        age: "4 min",
      },
    },
  ],
  additionalCounts: [
    { space: finance, kind: "Question", count: 2 },
    { space: finance, kind: "Approval", count: 139, blocking: 11 },
    { space: pricing, kind: "Review", count: 11 },
  ],
} satisfies Pick<WaitingOnYouProps, "records" | "additionalCounts">;
