import { inboxRequests } from "../../story-data/request-examples";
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
export const storyWaitingOnYouWorstCase = {
  records: inboxRequests.map(
    ({ id, spaceId, agent, ...row }): WaitingOnYouRecord => {
      const location = space(spaceId);
      if (!location)
        throw new Error("The inbox question needs a sample space.");
      const common = {
        id,
        space: { id: location.id, name: location.name },
        ageMinutes: ageMinutes(row.age),
      };
      if (row.kind === "Question") {
        const { options, ...request } = row;
        return {
          ...common,
          request: { ...request, asker: { name: agent } },
          options,
        };
      }
      return { ...common, request: { ...row, asker: { name: agent } } };
    },
  ),
  additionalCounts: [
    { space: finance, kind: "Question", count: 2 },
    { space: finance, kind: "Approval", count: 139, blocking: 11 },
    { space: pricing, kind: "Review", count: 11 },
  ],
} satisfies Pick<WaitingOnYouProps, "records" | "additionalCounts">;
