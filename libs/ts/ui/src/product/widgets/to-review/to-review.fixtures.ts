import {
  storyLatestResultPreviews,
  storyLatestResults,
} from "../latest-results/latest-results.fixtures";
import { person, world } from "../../story-data/world";
import type {
  ToReviewPendingResult,
  ToReviewProps,
  ToReviewResult,
} from "./to-review";

function reader(name: string) {
  const member = person(name);
  if (!member)
    throw new Error(
      "The review example requires a person from the sample cast.",
    );
  return member;
}

const elena = reader(world.me.name);
const org = world.org.name.toLowerCase();

export const storyToReviewResults: readonly ToReviewResult[] =
  storyLatestResults.map(
    ({
      id,
      taskKey,
      title,
      space,
      goal,
      agent,
      file,
      review,
      waitsOn,
      ageMinutes,
      reviewHref,
    }) => {
      const result = {
        id,
        taskKey,
        title,
        spaceId: space.id,
        goal: { id: `${space.id}:${goal}`, name: goal },
        agentName: agent.name,
        file,
        ageMinutes,
      };
      if (review === "to-review") {
        if (!waitsOn)
          throw new Error(
            "A task awaiting review must have a review recipient.",
          );
        return { ...result, review, waitsOn, reviewHref };
      }
      return { ...result, review };
    },
  );

export const storyToReviewInput = {
  results: storyToReviewResults,
  readerId: elena.id,
  seeAll: { href: `/${org}/home/files?view=to-review` },
} satisfies ToReviewProps;

export const storyToReviewInOps = {
  ...storyToReviewInput,
  spaceId: "research",
  seeAll: { href: `/${org}/research/files?view=to-review` },
} satisfies ToReviewProps;

export const storyToReviewWorstCase = [
  {
    id: "T-1208",
    taskKey: "T-1208",
    title:
      "Quarterly EMEA reconciliation and vendor master data cleanup for the Rotterdam office",
    agentName: "Reconciliation helper for EMEA",
    file: { kind: "ZIP", facts: "14 files · 2.4 GB" },
    goal: { id: "emea-close", name: "EMEA close" },
    spaceId: "ops",
    waitsOn: elena,
    ageMinutes: 48_960,
    review: "to-review",
    reviewHref: `/${org}/ops/tasks/T-1208?view=review`,
  },
  {
    id: "T-1207",
    taskKey: "T-1207",
    title: "請求書の確認",
    agentName: "Quill",
    file: { kind: "CSV", facts: "3 rows" },
    goal: { id: "invoice-review", name: "請求書" },
    spaceId: "crew",
    waitsOn: reader("Priya Nair"),
    ageMinutes: 4,
    review: "to-review",
  },
  {
    id: "T-1206",
    taskKey: "T-1206",
    title: "Überweisung an Müller GmbH",
    agentName: "Scout",
    file: {
      kind: "Sheet",
      facts: "1,240 rows",
      preview: storyLatestResultPreviews["november-match.xlsx"],
    },
    goal: { id: "vendor-payments", name: "Vendor payments" },
    spaceId: "ops",
    waitsOn: reader("Dana Brooks"),
    ageMinutes: 12_960,
    review: "to-review",
  },
] satisfies readonly ToReviewPendingResult[];
