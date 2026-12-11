import type { Meta, StoryObj } from "@storybook/react-vite";
import { InboxStory, type Scenario } from "../../../../sample/inbox-story";
import {
  goalConfirmations,
  reviewRequests,
} from "../../../../sample/review-evidence";

const meta = {
  title: "Spaces/Requests/Waiting on you/Full review",
  component: InboxStory,
  parameters: { layout: "fullscreen" },
  args: { state: "result-review" },
} satisfies Meta<typeof InboxStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function scenario(args: Scenario): Story {
  return {
    args,
    globals: args.phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

function review(
  state: Scenario["state"],
  name: keyof typeof reviewRequests,
  phone = false,
) {
  return scenario({ state, phone, request: reviewRequests[name] });
}

function confirmation(name: keyof typeof goalConfirmations, phone = false) {
  return scenario({
    state: "goal-achieved",
    phone,
    confirmation: goalConfirmations[name],
  });
}

export const RuleChange = {
  ...review("knowledge-review", "rule"),
  name: "A long Rule change",
};

export const RuleChangePhone = {
  ...review("knowledge-review", "rule", true),
  name: "A long Rule change · phone",
};

export const KnowledgeChanges = {
  ...review("knowledge-review", "severalChanges"),
  name: "Several Knowledge changes",
};

export const KnowledgeChangesPhone = {
  ...review("knowledge-review", "severalChanges", true),
  name: "Several Knowledge changes · phone",
};

export const GoalTerms = {
  ...review("goal-achieved", "terms"),
  name: "A goal’s terms",
};

export const GoalTermsPhone = {
  ...review("goal-achieved", "terms", true),
  name: "A goal’s terms · phone",
};

export const GoalChange = {
  ...review("goal-achieved", "goalChange"),
  name: "A goal change",
};

export const GoalChangePhone = {
  ...review("goal-achieved", "goalChange", true),
  name: "A goal change · phone",
};

export const LittleStated = {
  ...review("result-review", "littleStated"),
  name: "A result with little stated",
};

export const LittleStatedPhone = {
  ...review("result-review", "littleStated", true),
  name: "A result with little stated · phone",
};

export const ConfirmManyChecks = {
  ...confirmation("many"),
  name: "Confirm achieved with many checks",
};

export const ConfirmManyChecksPhone = {
  ...confirmation("many", true),
  name: "Confirm achieved with many checks · phone",
};

export const ConfirmRefused = {
  ...confirmation("refused"),
  name: "Confirm achieved, refused",
};

export const ConfirmRefusedPhone = {
  ...confirmation("refused", true),
  name: "Confirm achieved, refused · phone",
};
