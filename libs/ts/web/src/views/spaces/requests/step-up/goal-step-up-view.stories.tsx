import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, waitFor } from "storybook/test";
import { requiredFixture } from "../../../../sample/required-fixture";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  sampleGoalStepUp,
  sampleGoalLink,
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
  play: async ({ canvas, userEvent }) => {
    const pass = canvas.getByRole("checkbox", { name: "Pass this check" });
    await expect(pass).not.toHaveAttribute("aria-disabled", "true");
    await expect(
      canvas.getByRole("link", { name: "the interview notes" }),
    ).toHaveAttribute("href", "http://research.example.com/interview-notes");
    const confirm = canvas.getByRole("button", {
      name: "Confirm",
    });
    await expect(confirm).toHaveAttribute("aria-disabled", "true");
    pass.focus();
    await userEvent.keyboard("[Space]");
    await expect(pass).toBeChecked();
    await expect(confirm).not.toHaveAttribute("aria-disabled", "true");
    await userEvent.click(confirm);
    await expect(
      canvas.getByLabelText("Password", { exact: true }),
    ).toBeVisible();
  },
};
export const ReviewChecksAndConfirmPhone: Story = {
  name: "Review checks & confirm on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: ReviewChecksAndConfirm.play,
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
export const PasswordStep: Story = {
  name: "Password step",
  args: password,
  async play({ canvas, userEvent }) {
    const confirm = canvas.getByRole("button", { name: "Confirm" });
    const passwordField = () =>
      canvas.getByLabelText("Password", { exact: true });
    await userEvent.click(confirm);
    await expect(passwordField()).toHaveAccessibleDescription(
      "Enter your password.",
    );
    await expect(passwordField()).toHaveFocus();
    await userEvent.click(canvas.getByRole("button", { name: /^Back$/u }));
    await expect(
      canvas.queryByLabelText("Password", { exact: true }),
    ).toBeNull();
    await userEvent.click(confirm);
    await expect(passwordField()).not.toHaveAccessibleDescription(
      "Enter your password.",
    );
    await userEvent.click(confirm);
    await userEvent.type(passwordField(), "春天的研究笔记");
    await expect(passwordField()).not.toHaveAccessibleDescription(
      "Enter your password.",
    );
  },
};
export const PasswordStepPhone: Story = {
  name: "Password step on a phone",
  args: { ...password, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const WrongPassword: Story = {
  name: "Wrong password",
  args: {
    ...password,
    card: {
      ...password.card,
      refusal: {
        code: "step_up.password_mismatch",
        detail: "That password doesn't match. Nothing was recorded.",
      },
    },
  },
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

export const GoalLink: Story = {
  name: "Goal link",
  args: { model: sampleGoalLink() },
  play: async ({ args, canvas, canvasElement, userEvent }) => {
    await expect(canvasElement.innerText).not.toContain(
      "Each agent's own tool enforces its limits.",
    );
    const count = { name: "6 of 6 checks passed" };
    const seeDetails = canvas.getByRole("button", { name: "See details" });
    if (!args.phone)
      await expect(canvas.queryByRole("button", count)).not.toBeInTheDocument();
    await userEvent.click(seeDetails);
    await expect(
      canvas.getByText("Each agent's own tool enforces its limits."),
    ).toBeVisible();
    await expect(
      canvas.getAllByRole("link", { name: "crew-launch-preview.key" }),
    ).toHaveLength(6);
    const hideDetails = canvas.getByRole("button", { name: "Hide details" });
    const openedCount = canvas.getByRole("button", count);
    await expect(hideDetails).toBeVisible();
    await expect(openedCount).toHaveAttribute("aria-expanded", "true");
    await expect(openedCount).toHaveAttribute(
      "aria-controls",
      requiredFixture(
        hideDetails.getAttribute("aria-controls"),
        "check evidence panel",
      ),
    );
    await expect(
      canvas.getAllByText(/one planned task|1 planned task/u),
    ).toHaveLength(1);
    await expect(
      canvas.getByRole("link", { name: "See the goal" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: /^Confirm$/u }),
    ).toBeVisible();
    if (!args.phone) {
      openedCount.focus();
      await userEvent.keyboard("{Enter}");
      await expect(seeDetails).toHaveFocus();
      await userEvent.click(seeDetails);
    }
  },
};
export const GoalLinkPhone: Story = {
  name: "Goal link on a phone",
  args: { model: sampleGoalLink({ count: 8 }), phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, userEvent }) => {
    const checks = canvas.getByRole("button", { name: "8 of 8 checks passed" });
    await expect(checks).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(checks);
    await expect(
      canvas.getByText("Print contract is signed", { exact: true }),
    ).toBeVisible();
    const hide = canvas.getByRole("button", { name: "Hide details" });
    await expect(hide).toHaveAttribute("aria-expanded", "true");
    await expect(hide).toHaveAttribute(
      "aria-controls",
      requiredFixture(
        checks.getAttribute("aria-controls"),
        "check evidence panel",
      ),
    );
    await userEvent.click(hide);
    await expect(checks).toHaveAttribute("aria-expanded", "false");
  },
};
export const GoalLinkManyChecks: Story = {
  name: "Goal link with many checks",
  args: { model: sampleGoalLink({ count: 11, noPursuer: true }) },
  play: async ({ canvas, userEvent }) => {
    await expect(canvas.getByText("11 of 11", { exact: true })).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: /^11 of 11/u }),
    ).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "See details" }));
    await expect(
      canvas.getByRole("link", { name: "See the goal" }),
    ).toBeVisible();
    await expect(
      canvas.getAllByRole("link", { name: "crew-launch-preview.key" }),
    ).toHaveLength(11);
    await expect(
      canvas.queryByText(/checked by Miles/u),
    ).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Hide details" }));
  },
};
export const GoalLinkOneCheck: Story = {
  name: "Goal link with one check",
  args: { model: sampleGoalLink({ count: 1 }) },
};
export const GoalLinkClaimed: Story = {
  name: "Goal link claimed checks",
  args: { model: sampleGoalLink({ claimed: 2 }) },
  play: async ({ canvas, userEvent }) => {
    await expect(canvas.queryByRole("checkbox")).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: "Yes, ready" }));
    await waitFor(() =>
      expect(
        canvas.getByRole("heading", { name: "The launch page is ready" }),
      ).toHaveFocus(),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await waitFor(() =>
      expect(
        canvas.getByRole("heading", { name: "Print contract is signed" }),
      ).toHaveFocus(),
    );
  },
};
export const GoalLinkClaimedWithFile: Story = {
  name: "Goal link claimed check with a file",
  args: { model: sampleGoalLink({ claimed: 1, file: true }) },
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("link", { name: "crew-rollout-checklist.pdf" }),
    ).toBeVisible();
  },
};
const goalLinkPasswordModel = sampleGoalLink({ claimed: 1, password: true });
const goalLinkPassword = {
  ...password,
  model: goalLinkPasswordModel,
  passes: new Set(
    claimedChecks(
      requiredFixture(
        goalLinkPasswordModel.preview,
        "goal link password preview",
      ),
    ),
  ),
};
export const GoalLinkPassword: Story = {
  name: "Goal link password",
  args: goalLinkPassword,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const count = canvas.getByRole("button", { name: "6 of 6 checks passed" });
    await userEvent.click(count);
    await expect(
      canvas.getAllByRole("link", { name: "crew-launch-preview.key" }),
    ).toHaveLength(6);
    const field = canvas.getByLabelText("Your password");
    const confirm = canvas.getByRole("button", { name: /^Confirm$/u });
    const back = canvas.getByRole("button", { name: /^Back$/u });
    const viewport = requiredFixture(
      canvasElement.ownerDocument.defaultView,
      "story window",
    );
    await waitFor(async () => {
      await expect(field.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
      await expect(confirm.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        viewport.innerHeight,
      );
      await expect(back.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        viewport.innerHeight,
      );
    });
    await expect(
      canvas.queryByText("Each agent's own tool enforces its limits."),
    ).not.toBeInTheDocument();
    await userEvent.click(count);
  },
};
export const GoalLinkWrongPassword: Story = {
  name: "Goal link wrong password",
  args: { ...goalLinkPassword, card: WrongPassword.args?.card },
  play: async ({ canvas }) => {
    const password = canvas.getByLabelText("Your password", { exact: true });
    await expect(password).toHaveAttribute("aria-invalid", "true");
    await expect(password).toHaveAccessibleDescription(
      /password doesn't match/iu,
    );
    await expect(canvas.queryByText(/this request is still open/iu)).toBeNull();
  },
};
export const GoalLinkNotYet: Story = {
  name: "Goal link Not yet",
  args: {
    model: sampleGoalLink(),
    card: { ...initialCardState, mode: "declining" },
  },
};
export const GoalLinkConfirmed: Story = {
  name: "Goal link confirmed receipt",
  args: { model: sampleGoalLink({ receipt: "confirmed" }) },
};
export const GoalLinkNotYetReceipt: Story = {
  name: "Goal link Not yet receipt",
  args: { model: sampleGoalLink({ receipt: "notYet" }) },
};
export const GoalLinkRevised: Story = {
  name: "Goal link revised checks",
  args: { ...RevisedChecks.args, model: sampleGoalLink({ claimed: 1 }) },
};
export const GoalLinkClosed: Story = {
  name: "Goal link closed after a check changed",
  args: { ...RevisedChecks.args, model: sampleGoalLink({ closed: true }) },
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("heading", { name: /^Launch Crew$/u }),
    ).toBeVisible();
    await expect(canvas.getByText("A check no longer passes.")).toHaveAttribute(
      "role",
      "status",
    );
    await expect(canvas.queryByRole("alert")).not.toBeInTheDocument();
    await expect(canvas.getByRole("link", { name: "See goal" })).toBeVisible();
  },
};
export const GoalLinkLongNames: Story = {
  name: "Goal link long names",
  args: { model: sampleGoalLink({ long: true }) },
};
