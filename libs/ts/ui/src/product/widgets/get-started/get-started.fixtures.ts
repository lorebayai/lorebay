import { reconciliationSpace } from "../../story-data/work-examples";
import { agent, space } from "../../story-data/world";
import type { GetStartedProps } from "./get-started";

const ops = space("research");
const harbor = agent("Harbor");
if (!ops || !harbor)
  throw new Error("The setup example requires a sample space and its agent.");

export const storyGetStartedHome = {
  step: "join",
  data: { tool: harbor.vendor, space: ops.name, agent: harbor.name },
  connectHref: "#connect-your-tool",
  goalHref: "#set-a-goal",
} satisfies GetStartedProps;

export const storyGetStartedGallery = {
  ...storyGetStartedHome,
  size: "S",
  preview: true,
} satisfies GetStartedProps;

export const storyGetStartedWorstCase = {
  ...storyGetStartedHome,
  data: {
    ...storyGetStartedHome.data,
    tool: "Claude Code on bartholomew.featherstonehaugh-smythe@rowanfield.example",
    space: reconciliationSpace.name,
  },
} satisfies GetStartedProps;
