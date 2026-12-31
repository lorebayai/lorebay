import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  sampleRuleOpenChange,
  sampleRuleStepUp,
} from "../../../../sample/rule-step-up";
import {
  initialCardState,
  type RuleStepUpCardState,
} from "./rule-step-up-model";
import { RuleStepUpView } from "./rule-step-up-view";

const meta = {
  title: "Spaces/Requests/From a coding tool/Rule step-up",
  component: RuleStepUpView,
  parameters: { layout: "fullscreen" },
  args: {
    model: sampleRuleStepUp.oneChange,
    webBase: "",
    phone: false,
    online: true,
    cards: {},
    navigation: sampleNavigation(sharedFrame, fn()),
    onRetryOnline: fn(),
    onReload: fn(),
    onCloseConfirm: fn(),
    onPasswordChange: fn(),
    onApprove: fn(),
    onOpenDecline: fn(),
    onCloseDecline: fn(),
    onClearDeclineError: fn(),
    onDecline: fn(),
    onDismiss: fn(),
  },
} satisfies Meta<typeof RuleStepUpView>;

export default meta;
type Story = StoryObj<typeof meta>;

const phoneViewport = { viewport: { value: "phone", isRotated: false } };

const passwordState: RuleStepUpCardState = {
  ...initialCardState,
  mode: "confirming",
  needsPassword: true,
};

const passwordCard = {
  [sampleRuleOpenChange.id]: passwordState,
};

const wrongPasswordCard: Record<string, RuleStepUpCardState> = {
  [sampleRuleOpenChange.id]: {
    ...initialCardState,
    mode: "confirming",
    needsPassword: true,
    refusal: {
      code: "step_up.password_mismatch",
      detail: "That password doesn't match. Nothing was recorded.",
    },
  },
};

const lockedCard: Record<string, RuleStepUpCardState> = {
  [sampleRuleOpenChange.id]: {
    ...initialCardState,
    mode: "confirming",
    needsPassword: true,
    refusal: {
      code: "sign_in.locked",
      detail: "Too many tries. Try again at 2026-11-25T10:52:00.000Z.",
      retryAtLabel: "10:52 AM",
    },
  },
};

const revisedCard: Record<string, RuleStepUpCardState> = {
  [sampleRuleOpenChange.id]: {
    ...initialCardState,
    refusal: {
      code: "changed",
      detail: "This proposal changed since you opened it. Review the new text.",
    },
  },
};

export const OneChange: Story = {};

export const OneChangePhone: Story = {
  globals: phoneViewport,
  args: { phone: true },
};

const decliningCard: Record<string, RuleStepUpCardState> = {
  [sampleRuleOpenChange.id]: {
    ...initialCardState,
    mode: "declining",
  },
};

export const PasswordStep: Story = {
  args: { cards: passwordCard },
  render: function PasswordEntry(args) {
    const [password, setPassword] = useState("");
    return (
      <RuleStepUpView
        {...args}
        cards={{
          [sampleRuleOpenChange.id]: {
            ...passwordState,
            password,
          },
        }}
        onPasswordChange={(_, value) => {
          setPassword(value);
        }}
      />
    );
  },
};

export const PasswordStepPhone: Story = {
  ...PasswordStep,
  globals: phoneViewport,
  args: { cards: passwordCard, phone: true },
};

export const Declining: Story = {
  args: { cards: decliningCard },
};

export const DecliningPhone: Story = {
  globals: phoneViewport,
  args: { cards: decliningCard, phone: true },
};

export const HandbookChange: Story = {
  args: { model: sampleRuleStepUp.handbookChange, cards: passwordCard },
};

export const HandbookChangePhone: Story = {
  globals: phoneViewport,
  args: { ...HandbookChange.args, phone: true },
};

export const WrongPassword: Story = {
  args: { cards: wrongPasswordCard },
};

export const WrongPasswordPhone: Story = {
  globals: phoneViewport,
  args: { cards: wrongPasswordCard, phone: true },
};

export const Locked: Story = {
  args: { cards: lockedCard },
};

export const LockedPhone: Story = {
  globals: phoneViewport,
  args: { cards: lockedCard, phone: true },
};

export const SignInCannotApprove: Story = {
  args: { signInNotice: "cant_approve" },
};

export const SignInCannotApprovePhone: Story = {
  globals: phoneViewport,
  args: { signInNotice: "cant_approve", phone: true },
};

export const SignInOtherAccount: Story = {
  args: { signInNotice: "other_account" },
};

export const SignInOtherAccountPhone: Story = {
  globals: phoneViewport,
  args: { signInNotice: "other_account", phone: true },
};

export const SignInUnfinished: Story = {
  args: { signInNotice: "unfinished" },
};

export const SignInUnfinishedPhone: Story = {
  globals: phoneViewport,
  args: { signInNotice: "unfinished", phone: true },
};

export const SignInTooLong: Story = {
  args: { signInNotice: "too_long" },
};

export const SignInTooLongPhone: Story = {
  globals: phoneViewport,
  args: { signInNotice: "too_long", phone: true },
};

export const SignInCheckRequest: Story = {
  args: { signInNotice: "check_request" },
};

export const SignInCheckRequestPhone: Story = {
  globals: phoneViewport,
  args: { signInNotice: "check_request", phone: true },
};

export const SignInCheckRequestExpired: Story = {
  args: { signInNotice: "check_request_expired" },
};

export const SignInCheckRequestExpiredPhone: Story = {
  globals: phoneViewport,
  args: { signInNotice: "check_request_expired", phone: true },
};

export const SignInOtherAccountSent: Story = {
  args: { signInNotice: "other_account_sent" },
};

export const SignInOtherAccountSentPhone: Story = {
  globals: phoneViewport,
  args: { signInNotice: "other_account_sent", phone: true },
};

export const SignInMissing: Story = {
  args: { signInNotice: "missing" },
};

export const SignInMissingPhone: Story = {
  globals: phoneViewport,
  args: { signInNotice: "missing", phone: true },
};

export const TwoChanges: Story = {
  args: { model: sampleRuleStepUp.twoChanges },
};

export const TwoChangesPhone: Story = {
  globals: phoneViewport,
  args: { model: sampleRuleStepUp.twoChanges, phone: true },
};

export const OneDecidedOfTwo: Story = {
  args: { model: sampleRuleStepUp.oneDecidedOfTwo },
};

export const Receipt: Story = {
  args: { model: sampleRuleStepUp.receipt },
};

export const ReceiptPhone: Story = {
  globals: phoneViewport,
  args: { model: sampleRuleStepUp.receipt, phone: true },
};

export const Revised: Story = {
  args: { cards: revisedCard },
};

export const OutOfDate: Story = {
  args: { model: sampleRuleStepUp.outOfDate },
};

export const ReadOnly: Story = {
  args: { model: sampleRuleStepUp.readOnly },
};

export const HandbookChangeOpen: Story = {
  args: { model: sampleRuleStepUp.handbookChange },
};

export const HandbookChangeOpenPhone: Story = {
  globals: phoneViewport,
  args: { model: sampleRuleStepUp.handbookChange, phone: true },
};

const singleRemovalModel = {
  ...sampleRuleStepUp.oneChange,
  changes: sampleRuleStepUp.oneChange.changes.map((change) =>
    change.kind === "open"
      ? {
          ...change,
          proposal: {
            ...change.proposal,
            before: {
              name: "Crew plan claims",
              path: change.proposal.entry.path,
              summary: "What an agent may claim about Crew.",
              rule: true,
            },
            previousBody: "Crew: up to 25 users; phone support is Fleet-only.",
            change: {
              ...change.proposal.change,
              entry: null,
            },
          },
        }
      : change,
  ),
};

export const SingleRemoval: Story = {
  args: { model: singleRemovalModel },
};

export const SingleRemovalPhone: Story = {
  globals: phoneViewport,
  args: { model: singleRemovalModel, phone: true },
};

export const NoLongerARule: Story = {
  args: { model: sampleRuleStepUp.noLongerARule },
};

export const NoLongerARulePhone: Story = {
  globals: phoneViewport,
  args: { model: sampleRuleStepUp.noLongerARule, phone: true },
};

export const RefreshFailed: Story = {
  args: { model: sampleRuleStepUp.twoChanges, refreshFailed: true },
};

export const RefreshFailedPhone: Story = {
  globals: phoneViewport,
  args: {
    model: sampleRuleStepUp.twoChanges,
    refreshFailed: true,
    phone: true,
  },
};

const cardRefreshFailedCard: Record<string, RuleStepUpCardState> = {
  [sampleRuleOpenChange.id]: {
    ...initialCardState,
    pending: true,
    refusal: {
      code: "refresh_failed",
      detail:
        "Couldn’t refresh this request. Reload to check the latest state.",
    },
  },
};

export const CardRefreshFailed: Story = {
  args: { cards: cardRefreshFailedCard },
};

export const CardRefreshFailedPhone: Story = {
  globals: phoneViewport,
  args: { cards: cardRefreshFailedCard, phone: true },
};

export const Blocked: Story = {
  args: { online: false },
};

export const LongText: Story = {
  tags: ["rtl"],
  args: { model: sampleRuleStepUp.longText },
};

export const LongTextPhone: Story = {
  tags: ["rtl"],
  globals: phoneViewport,
  args: { model: sampleRuleStepUp.longText, phone: true },
};

const longChangeId =
  sampleRuleStepUp.longText.changes[0]?.id ?? sampleRuleOpenChange.id;

const unreadRefreshModel = {
  ...sampleRuleStepUp.twoChanges,
  changes: [
    sampleRuleStepUp.longText.changes[0] ?? sampleRuleOpenChange,
    sampleRuleStepUp.twoChanges.changes[1] ?? sampleRuleOpenChange,
  ],
};

const longPasswordState: RuleStepUpCardState = {
  ...initialCardState,
  mode: "confirming",
  needsPassword: true,
};

const longPasswordCard: Record<string, RuleStepUpCardState> = {
  [longChangeId]: longPasswordState,
};

export const PasswordEnterBlocked: Story = {
  globals: phoneViewport,
  args: {
    model: unreadRefreshModel,
    cards: longPasswordCard,
    phone: true,
    online: true,
    onApprove: fn(),
  },
  render: function LongPasswordEntry(args) {
    const [password, setPassword] = useState("");
    const [revision, setRevision] = useState(1);
    const first = args.model.changes[0];
    const nextHash = (hash: string) => `${hash}-rev-${String(revision)}`;
    const model =
      first?.kind === "open"
        ? {
            ...args.model,
            changes: [
              {
                ...first,
                hash: nextHash(first.hash),
                proposal: {
                  ...first.proposal,
                  change: {
                    ...first.proposal.change,
                    hash: nextHash(first.proposal.change.hash),
                  },
                },
              },
              ...args.model.changes.slice(1),
            ],
          }
        : args.model;
    return (
      <div style={{ paddingBottom: "100vh" }}>
        <RuleStepUpView
          {...args}
          model={model}
          cards={{
            [longChangeId]: {
              ...longPasswordState,
              password,
            },
          }}
          onPasswordChange={(_, value) => {
            setPassword(value);
          }}
        />
        {revision === 1 && (
          <button
            type="button"
            data-refresh-rule=""
            onClick={() => {
              setRevision((n) => n + 1);
            }}
          >
            Refresh rule
          </button>
        )}
      </div>
    );
  },
  async play({ canvasElement, args }) {
    const canvas = within(canvasElement);
    const input = await canvas.findByLabelText(/password/i, {
      selector: "input",
    });
    input.scrollIntoView({ block: "start", behavior: "instant" });
    input.focus({ preventScroll: true });
    const refresh = canvasElement.querySelector<HTMLButtonElement>(
      "[data-refresh-rule]",
    );
    if (!refresh) throw new Error("Expected the refresh trigger.");
    refresh.click();
    const form = input.closest("form");
    if (!form) throw new Error("Expected the password confirmation form.");
    await waitFor(async () => {
      await expect(
        within(form).getByRole("button", { name: "Show the rest" }),
      ).toBeVisible();
    });
    await userEvent.keyboard("example-pass{Enter}");
    await expect(input).toHaveValue("example-pass");
    await expect(input).not.toHaveAccessibleDescription("Enter your password.");
    await expect(args.onApprove).not.toHaveBeenCalled();
  },
};

export const PasswordOfflineBlocked: Story = {
  globals: phoneViewport,
  args: {
    model: sampleRuleStepUp.longText,
    cards: longPasswordCard,
    phone: true,
    online: false,
    onApprove: fn(),
  },
  async play({ canvasElement, args }) {
    const canvas = within(canvasElement);
    const input = await canvas.findByLabelText(/password/i, {
      selector: "input",
    });
    await userEvent.type(input, "{Enter}");
    const form = input.closest("form");
    if (!form) throw new Error("Expected the password confirmation form.");
    form.requestSubmit();
    await expect(input).not.toHaveAccessibleDescription("Enter your password.");
    await expect(args.onApprove).not.toHaveBeenCalled();
  },
};

const heldEditModel = {
  ...sampleRuleStepUp.oneChange,
  changes: sampleRuleStepUp.oneChange.changes.map((change) =>
    change.kind === "open"
      ? {
          ...change,
          edited: true,
          proposal: {
            ...change.proposal,
            before: {
              name:
                change.proposal.change.entry?.name ??
                change.proposal.entry.path,
              path: change.proposal.entry.path,
              summary: "",
              rule: false,
            },
            change: {
              ...change.proposal.change,
              entry: change.proposal.change.entry
                ? {
                    ...change.proposal.change.entry,
                    summary: ">= 100 units qualify for bulk orders",
                  }
                : null,
            },
          },
        }
      : change,
  ),
};

export const HeldEdit: Story = {
  args: { model: heldEditModel },
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByText(
        "This is your edit of the proposal. Approving puts your text in force.",
      ),
    ).toBeInTheDocument();
  },
};

export const HeldEditPhone: Story = {
  globals: phoneViewport,
  args: { model: heldEditModel, phone: true },
};

const movedRuleModel = {
  ...sampleRuleStepUp.handbookChange,
  changes: sampleRuleStepUp.handbookChange.changes.map((change) => ({
    ...change,
    proposal: {
      ...change.proposal,
      placement: "Moves to Support (1), after Response times",
      before: {
        name: change.proposal.change.entry.name,
        path: "policies/crew-plan-claims",
        summary: change.proposal.change.entry.summary,
        rule: true,
      },
      change: {
        ...change.proposal.change,
        text_changed: false,
        difference: [],
        entry: {
          ...change.proposal.change.entry,
          path: "support/crew-plan-claims",
        },
      },
    },
  })),
};

export const MovedRule: Story = {
  args: { model: movedRuleModel },
  async play({ canvasElement, userEvent }) {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("policies/crew-plan-claims")).toBeVisible();
    await expect(canvas.getByText("support/crew-plan-claims")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "See details" }));
    await waitFor(() =>
      expect(
        canvas.getByText("Moves to Support (1), after Response times"),
      ).toBeVisible(),
    );
  },
};

export const UnchangedSummary: Story = {
  args: { model: sampleRuleStepUp.handbookChange },
  async play({ canvasElement, userEvent }) {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "See details" }));
    await waitFor(() => expect(canvas.getByText("About")).toBeVisible());
    await expect(
      canvas.getByText("What an agent may claim about Crew."),
    ).toBeVisible();
  },
};

const newRuleEditedPathModel = {
  ...sampleRuleStepUp.oneChange,
  changes: sampleRuleStepUp.oneChange.changes.map((change) =>
    change.kind === "open"
      ? {
          ...change,
          edited: true,
          proposal: {
            ...change.proposal,
            before: null,
            entry: {
              ...change.proposal.entry,
              path: "policies/team-guidelines",
            },
            change: {
              ...change.proposal.change,
              entry: change.proposal.change.entry
                ? {
                    ...change.proposal.change.entry,
                    path: "support/team-guidelines",
                  }
                : null,
            },
          },
        }
      : change,
  ),
};

export const NewRuleEditedPath: Story = {
  args: { model: newRuleEditedPathModel },
  async play({ canvasElement, userEvent }) {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "See details" }));
    await waitFor(() =>
      expect(
        canvas.getByRole("link", { name: "support/team-guidelines" }),
      ).toBeVisible(),
    );
    await expect(
      canvas.queryByText("policies/team-guidelines"),
    ).not.toBeInTheDocument();
  },
};
