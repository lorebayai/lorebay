import { resultGoal, resultScenarios } from "../../story-data/result-examples";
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
        goal: resultGoal(goal, space.id),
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

const { emeaClose, invoiceReview, mullerTransfer } = resultScenarios;

export const storyToReviewWorstCase = [
  {
    ...emeaClose,
    id: emeaClose.taskKey,
    agentName: emeaClose.agent,
    waitsOn: elena,
    review: "to-review",
    reviewHref: `/${org}/${emeaClose.spaceId}/tasks/${emeaClose.taskKey}?view=review`,
  },
  {
    ...invoiceReview,
    id: invoiceReview.taskKey,
    agentName: invoiceReview.agent,
    waitsOn: reader("Priya Nair"),
    review: "to-review",
  },
  {
    ...mullerTransfer,
    id: mullerTransfer.taskKey,
    agentName: mullerTransfer.agent,
    file: {
      ...mullerTransfer.file,
      preview: storyLatestResultPreviews["november-match.xlsx"],
    },
    waitsOn: reader("Dana Brooks"),
    review: "to-review",
  },
] satisfies readonly ToReviewPendingResult[];
