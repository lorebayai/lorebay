import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { requiredFixture } from "../../../../sample/required-fixture";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  sampleGoalStepUp,
  sampleRevisedGoalStepUp,
  goalStepUpReceipt,
} from "../../../../sample/goal-step-up";
import { GoalStepUpView } from "./goal-step-up-view";
import { claimedChecks } from "./model";
import { initialCardState } from "./rule-step-up-model";

const meta = {
  title: "Spaces/Requests/From a coding tool/Goal step-up",
  component: GoalStepUpView,
  parameters: { layout: "fullscreen" },
  args: {
    model: sampleGoalStepUp,
    webBase: "",
    phone: false,
    online: true,
    navigation: sampleNavigation(sharedFrame, fn()),
    card: initialCardState,
    passes: new Set<string>(),
    onPasses: fn(),
    onConfirm: fn(),
    onNotYet: fn(),
    onMode: fn(),
    onPassword: fn(),
    onClearError: fn(),
    onRetryOnline: fn(),
    onReload: fn(),
  },
  render: function Story(args) {
    const [passes, setPasses] = useState(args.passes);
    const [card, setCard] = useState(args.card);
    return (
      <GoalStepUpView
        {...args}
        card={card}
        passes={passes}
        onPasses={(key, checked) => {
          setPasses((current) => {
            const next = new Set(current);
            if (checked) next.add(key);
            else next.delete(key);
            return next;
          });
        }}
        onMode={(mode) => {
          setCard({ ...initialCardState, mode });
        }}
        onPassword={(password) => {
          setCard((current) => ({ ...current, password }));
        }}
        onConfirm={() => {
          setCard((current) => ({
            ...current,
            mode: "confirming",
            needsPassword: true,
          }));
        }}
      />
    );
  },
} satisfies Meta<typeof GoalStepUpView>;
export default meta;
type Story = StoryObj<typeof meta>;
export const ReviewChecksAndConfirm: Story = {
  name: "Review checks & confirm",
};
export const ReviewChecksAndConfirmPhone: Story = {
  name: "Review checks & confirm on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
const password = {
  card: {
    ...initialCardState,
    mode: "confirming" as const,
    needsPassword: true,
  },
  passes: new Set(
    claimedChecks(
      requiredFixture(sampleGoalStepUp.preview, "goal confirmation"),
    ),
  ),
};
export const PasswordStep: Story = { name: "Password step", args: password };
export const PasswordStepPhone: Story = {
  name: "Password step on a phone",
  args: { ...password, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const RevisedChecks: Story = {
  name: "Revised checks",
  args: {
    model: sampleRevisedGoalStepUp,
    card: {
      ...initialCardState,
      refusal: {
        code: "changed",
        detail:
          "The checks changed. Review the current evidence and pass each claimed check again.",
      },
    },
  },
};
export const NotYetTakesAReason: Story = {
  name: "Not yet takes a reason",
  args: { card: { ...initialCardState, mode: "declining" } },
};
export const ConfirmedReceipt: Story = {
  name: "Confirmed receipt",
  args: { model: goalStepUpReceipt(false) },
};
export const NotYetReceipt: Story = {
  name: "Not yet receipt",
  args: { model: goalStepUpReceipt(true) },
};
export const Stale: Story = {
  args: {
    model: {
      ...sampleGoalStepUp,
      status: "stale",
      hears: null,
      preview: undefined,
      canNotYet: false,
    },
  },
};
export const Withdrawn: Story = {
  args: {
    model: {
      ...sampleGoalStepUp,
      status: "withdrawn",
      hears: null,
      preview: undefined,
      canNotYet: false,
    },
  },
};
