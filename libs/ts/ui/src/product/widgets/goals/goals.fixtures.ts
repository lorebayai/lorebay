import { space } from "../../story-data/world";
import type { GoalWidgetGoal } from "../my-goals";
import { storyGoals, storyWorstGoals } from "../my-goals/my-goals.fixtures";
import type { SpaceGoal } from "./goals";

function requireOwners(goals: readonly GoalWidgetGoal[]): readonly SpaceGoal[] {
  if (!goals.every((goal): goal is SpaceGoal => goal.owner !== undefined)) {
    throw new Error("Goals story fixtures require owners");
  }
  return goals;
}

export const storyGoalsSpace = space("crew");
export const storyGoalsInput = requireOwners(storyGoals);
export const storyGoalsWorstCase = requireOwners(storyWorstGoals);
