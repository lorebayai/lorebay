import type { Meta, StoryObj } from "@storybook/react-vite";
import { createRef } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { InboxStory, type Scenario } from "../../../../sample/inbox-story";
import {
  goalConfirmations,
  refundGuideAddresses,
  reviewRequests,
} from "../../../../sample/review-evidence";
import { requiredFixture } from "../../../../sample/required-fixture";
import { routePath } from "../../../../routes";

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

export const OwnRuleChange = {
  ...review("knowledge-review", "ownRule"),
  name: "Your own Rule change",
};

export const OwnRuleChangePhone = {
  ...review("knowledge-review", "ownRule", true),
  name: "Your own Rule change · phone",
};

export const SomeoneElsesRuleChange = {
  ...review("knowledge-review", "othersRule"),
  name: "Someone else’s Rule change",
};

export const KnowledgeChange: Story = {
  ...review("knowledge-review", "oneChange"),
  name: "One Knowledge change",
  play: async ({ canvas }) => {
    await expect(canvas.getByText(refundGuideAddresses.before)).toBeVisible();
    await expect(canvas.getByText(refundGuideAddresses.after)).toBeVisible();
  },
};

export const KnowledgeChangePhone = {
  ...KnowledgeChange,
  ...review("knowledge-review", "oneChange", true),
  name: "One Knowledge change · phone",
};

export const KnowledgeChangeApproved = {
  ...scenario({
    state: "knowledge-change-approved",
    request: {
      question: "Review one change to Crew plan limits.",
      changes: undefined,
      review: undefined,
    },
  }),
  name: "One Knowledge change, approved",
};

export const KnowledgeChangeApprovedPhone = {
  ...scenario({
    state: "knowledge-change-approved",
    phone: true,
    request: {
      question: "Review one change to Crew plan limits.",
      changes: undefined,
      review: undefined,
    },
  }),
  name: "One Knowledge change, approved · phone",
};

export const KnowledgeChangeRefused = {
  ...scenario({
    state: "knowledge-change-refused",
    request: reviewRequests.oneChange,
  }),
  name: "One Knowledge change, refused",
};

export const KnowledgeChangeRefusedPhone = {
  ...scenario({
    state: "knowledge-change-refused",
    phone: true,
    request: reviewRequests.oneChange,
  }),
  name: "One Knowledge change, refused · phone",
};

export const KnowledgeChanges = {
  ...review("knowledge-review", "severalChanges"),
  name: "Several Knowledge changes",
};

export const KnowledgeChangesPhone = {
  ...review("knowledge-review", "severalChanges", true),
  name: "Several Knowledge changes · phone",
};

export const DeclineReasonKeptWhenWithdrawn: Story = {
  ...review("knowledge-review", "oneChange"),
  name: "One Knowledge change, decline reason kept when withdrawn",
  async play({ args, mount, canvasElement }) {
    const withdraw = createRef<() => void>();
    await mount(<InboxStory {...args} withdraw={withdraw} />);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Decline" }));
    const change = requiredFixture(
      reviewRequests.oneChange.review.proposals[0],
      "proposal",
    );
    const words = "Refunds still wait for finance to approve them.";
    await userEvent.type(await page.findByRole("textbox"), words);
    withdraw.current?.();
    await expect(
      await page.findByText("Not sent from this page"),
    ).toBeVisible();
    await expect(page.getByText(words)).toBeVisible();
    await expect(page.getByText(change.title)).toBeVisible();
    await expect(
      page.getByText("This request is no longer open."),
    ).toBeVisible();
    await expect(page.getByRole("button", { name: "Copy" })).toBeVisible();
    await userEvent.click(page.getByRole("button", { name: "Dismiss" }));
    await waitFor(async () => {
      await expect(page.queryByText(words)).not.toBeInTheDocument();
    });
  },
};

export const DeclineReasonKeptWhenWithdrawnPhone: Story = {
  ...DeclineReasonKeptWhenWithdrawn,
  name: "One Knowledge change, decline reason kept when withdrawn · phone",
  args: { ...DeclineReasonKeptWhenWithdrawn.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

async function assertNoOverlap(canvasElement: HTMLElement) {
  const page = within(canvasElement.ownerDocument.body);
  const trigger = await page.findByRole("button", {
    name: /Update the Crew plan policy/,
  });
  const proposal = trigger.closest("h3")?.parentElement;
  await expect(proposal).toBeInstanceOf(HTMLElement);
  if (!(proposal instanceof HTMLElement)) return;
  await expect(proposal.querySelector("[data-sticky]")).toBeNull();
  const end = proposal.querySelector("[data-text-end]");
  await expect(end).toBeInstanceOf(HTMLElement);
  if (!(end instanceof HTMLElement)) return;
  const endRect = end.getBoundingClientRect();
  const showRest = await within(proposal).findByRole("button", {
    name: "Show the rest",
  });
  await expect(showRest.getBoundingClientRect().top).toBeGreaterThanOrEqual(
    endRect.top - 1,
  );
}

export const BatchWithLongSecond: Story = {
  ...review("knowledge-review", "longBatch"),
  name: "Batch of two with long second item",
  async play({ canvasElement }) {
    await assertNoOverlap(canvasElement);
  },
};

export const BatchWithLongSecondPhone: Story = {
  ...review("knowledge-review", "longBatch", true),
  name: "Batch of two with long second item · phone",
  async play({ canvasElement }) {
    await assertNoOverlap(canvasElement);
  },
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

export const GoalChangeHandOff = {
  ...scenario({
    state: "goal-achieved",
    request: {
      ...reviewRequests.goalChange,
      stepUpHref: routePath("request_link", { token: "R-41" }),
      stepUpScope: { spaceId: "research" },
      requiresStepUp: true,
    },
  }),
  name: "A goal change · hand-off",
};

export const GoalChangeHandOffPhone = {
  ...scenario({
    state: "goal-achieved",
    phone: true,
    request: {
      ...reviewRequests.goalChange,
      stepUpHref: routePath("request_link", { token: "R-41" }),
      stepUpScope: { spaceId: "research" },
      requiresStepUp: true,
    },
  }),
  name: "A goal change · hand-off · phone",
};

export const GoalDrop = review("goal-achieved", "goalDrop");

export const GoalReversal = review("goal-achieved", "goalReversal");

export const LittleStated = {
  ...review("result-review", "littleStated"),
  name: "A result with little stated",
};

export const LittleStatedPhone = {
  ...review("result-review", "littleStated", true),
  name: "A result with little stated · phone",
};

export const NoChecks = {
  ...review("result-review", "noChecks"),
  name: "A result without checks",
};

export const NoChecksPhone = {
  ...review("result-review", "noChecks", true),
  name: "A result without checks · phone",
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
