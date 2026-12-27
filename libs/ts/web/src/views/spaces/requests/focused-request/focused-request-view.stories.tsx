import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ComponentProps } from "react";
import { expect, userEvent, within } from "storybook/test";
import {
  focusedCrewSpace,
  focusedHarbor,
  focusedLongApproval,
  focusedOpsSpace,
  focusedQuill,
  focusedRecoverySample,
  focusedRelayedReceipt,
  focusedResolvedOutcome,
  focusedResolvedReceipt,
  focusedScout,
  focusedSpacelessQuestion,
  focusedStaleNotice,
  focusedStaleOutcome,
  focusedStandaloneQuestion,
  focusedTaskApproval,
  focusedTaskQuestion,
  focusedWithdrawnNotice,
} from "../../../../sample/focused-request";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import type { DecisionDetails, HeldPick, Outcome, Receipt } from "../request";
import {
  FocusedRequestRecovery,
  FocusedRequestView,
  type FocusedRequestViewProps,
} from "./focused-request-view";

type RecoverySample = {
  detail: string;
  unsentLabel?: string;
  unsentText?: string;
  outcome: Outcome;
  receipt: Receipt;
};

function InteractiveFocusedRequest({
  initialOutcome,
  initialReceipt,
  initialHoldMs,
  initialRecovery,
  relayedNotMe = false,
  allowedVerbs = ["Answered", "Approved", "Declined"],
  ...props
}: Omit<
  FocusedRequestViewProps,
  "onDecision" | "isDecisionAllowed" | "navigation" | "recovery"
> & {
  initialOutcome?: Outcome;
  initialReceipt?: Receipt;
  initialHoldMs?: number;
  initialRecovery?: RecoverySample;
  relayedNotMe?: boolean;
  allowedVerbs?: readonly string[];
}) {
  const [open, setOpen] = useState(true);
  const [outcome, setOutcome] = useState<Outcome | undefined>(initialOutcome);
  const [receipt, setReceipt] = useState<Receipt | undefined>(initialReceipt);
  const [takenBack, setTakenBack] = useState(false);
  const [held, setHeld] = useState<HeldPick | undefined>(() =>
    initialHoldMs === undefined
      ? undefined
      : { until: Date.now() + initialHoldMs },
  );
  const [failedWrite, setFailedWrite] = useState<RecoverySample | undefined>(
    initialRecovery,
  );

  const recovery = failedWrite ? (
    <FocusedRequestRecovery
      detail={failedWrite.detail}
      unsentLabel={failedWrite.unsentLabel}
      unsentText={failedWrite.unsentText}
      phone={props.phone}
      onRetry={() => {
        setOutcome(failedWrite.outcome);
        setReceipt(failedWrite.receipt);
        setFailedWrite(undefined);
      }}
    />
  ) : undefined;

  const shownReceipt = takenBack
    ? {
        words: "Taken back",
        when: receipt?.when ?? "",
        action: {
          label: "Undo",
          run: () => {
            setTakenBack(false);
          },
        },
      }
    : relayedNotMe && receipt
      ? {
          ...receipt,
          action: {
            label: "Not me",
            run: () => {
              setTakenBack(true);
            },
          },
        }
      : receipt;

  return (
    <FocusedRequestView
      {...props}
      open={props.open ?? open}
      onClose={() => {
        setOpen(false);
        props.onClose?.();
      }}
      navigation={sampleNavigation(sharedFrame)}
      outcome={outcome}
      receipt={shownReceipt}
      held={held}
      recovery={recovery}
      onUndo={
        held
          ? () => {
              setHeld(undefined);
              setOutcome(undefined);
            }
          : undefined
      }
      isDecisionAllowed={(verb) =>
        !outcome && !held && !failedWrite && allowedVerbs.includes(verb)
      }
      onDecision={(
        verb: string,
        answer: string,
        _pointer?: boolean,
        details?: DecisionDetails,
      ) => {
        if (verb === "Answered" && details?.pickedOptionId) {
          setHeld({ until: Date.now() + 10_000 });
          setOutcome({ verb: "Answered", answer });
          return;
        }
        setOutcome({
          verb,
          answer,
          message:
            verb === "Declined"
              ? details?.reason
                ? `Declined · ${details.reason}`
                : "Declined"
              : details?.reason,
        });
      }}
    />
  );
}

const meta = {
  title: "Spaces/Requests/Waiting on you/Focused request",
  component: InteractiveFocusedRequest,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof InteractiveFocusedRequest>;

export default meta;
type Story = StoryObj<typeof meta>;

export const QuestionPage: Story = {
  tags: ["rtl"],
  name: "Standalone request page · pending Question",
  args: {
    variant: "page",
    phone: false,
    request: focusedStandaloneQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    back: { href: focusedCrewSpace.href, label: "Back to Crew launch" },
    allowedVerbs: ["Answered"],
  },
  play: async ({ canvas }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: /Dec 10/i }),
    );
    await expect(
      await canvas.findByRole("button", { name: "Undo" }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Undo" }));
    await expect(
      await canvas.findByRole("button", { name: /Dec 10/i }),
    ).toBeEnabled();
  },
};

export const QuestionPagePhone: Story = {
  tags: ["rtl"],
  name: "Phone · standalone Question page",
  args: {
    ...QuestionPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ApprovalPage: Story = {
  tags: ["rtl"],
  name: "Standalone request page · Approval",
  args: {
    variant: "page",
    phone: false,
    request: focusedTaskApproval,
    actor: focusedScout.actor,
    space: focusedOpsSpace,
    provenance: focusedScout.provenance,
    back: { href: focusedOpsSpace.href, label: "Back to Ops & support" },
    allowedVerbs: ["Approved", "Declined"],
  },
};

export const ApprovalPagePhone: Story = {
  tags: ["rtl"],
  name: "Phone · standalone Approval page",
  args: {
    ...ApprovalPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnlyPage: Story = {
  name: "Standalone request page · viewer without decision access",
  args: {
    variant: "page",
    phone: false,
    request: focusedTaskApproval,
    actor: focusedScout.actor,
    space: focusedOpsSpace,
    provenance: focusedScout.provenance,
    back: { href: focusedOpsSpace.href, label: "Back to Ops & support" },
    readOnlyHint: `Only ${focusedScout.sponsor} can decide.`,
    allowedVerbs: [],
  },
};

export const ReadOnlyPagePhone: Story = {
  name: "Phone · standalone viewer without decision access",
  args: {
    ...ReadOnlyPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ResolvedPage: Story = {
  name: "Standalone request page · settled receipt",
  args: {
    variant: "page",
    phone: false,
    request: focusedStandaloneQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    initialOutcome: focusedResolvedOutcome,
    initialReceipt: focusedResolvedReceipt,
    allowedVerbs: [],
  },
};

export const ResolvedPagePhone: Story = {
  name: "Phone · standalone settled receipt",
  args: {
    ...ResolvedPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RelayedPage: Story = {
  name: "Standalone request page · relayed decision with Not me",
  args: {
    variant: "page",
    phone: false,
    request: focusedStandaloneQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    initialOutcome: focusedResolvedOutcome,
    initialReceipt: focusedRelayedReceipt,
    relayedNotMe: true,
    allowedVerbs: [],
  },
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText(
        /in chat, relayed by Harbor \(Claude\), which raised R-12/,
      ),
    ).toBeVisible();
    await expect(
      canvas.getByText(/Go with Dec 10 before the call/),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Not me" }),
    );
    await expect(await canvas.findByText("Taken back")).toBeVisible();
    await userEvent.click(await canvas.findByRole("button", { name: "Undo" }));
    await expect(
      await canvas.findByRole("button", { name: "Not me" }),
    ).toBeVisible();
  },
};

export const RelayedPagePhone: Story = {
  name: "Phone · standalone relayed decision with Not me",
  args: {
    ...RelayedPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RelayedDrawer: Story = {
  name: "Request drawer · relayed decision with Not me",
  args: {
    variant: "drawer",
    phone: false,
    request: focusedTaskQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    initialOutcome: focusedResolvedOutcome,
    initialReceipt: focusedRelayedReceipt,
    relayedNotMe: true,
    allowedVerbs: [],
  },
};

export const RelayedDrawerPhone: Story = {
  name: "Phone · request drawer relayed decision with Not me",
  args: {
    ...RelayedDrawer.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WithdrawnPage: Story = {
  name: "Standalone request page · withdrawn",
  args: {
    variant: "page",
    phone: false,
    request: focusedStandaloneQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    notice: focusedWithdrawnNotice,
    allowedVerbs: [],
  },
};

export const WithdrawnPagePhone: Story = {
  name: "Phone · standalone withdrawn request",
  args: {
    ...WithdrawnPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const StalePage: Story = {
  name: "Standalone request page · stale conflict",
  args: {
    variant: "page",
    phone: false,
    request: focusedStandaloneQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    initialOutcome: focusedStaleOutcome,
    notice: focusedStaleNotice,
    allowedVerbs: [],
  },
};

export const StalePagePhone: Story = {
  name: "Phone · standalone stale conflict",
  args: {
    ...StalePage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RecoveryPage: Story = {
  name: "Standalone request page · retry recovery",
  args: {
    variant: "page",
    phone: false,
    request: focusedStandaloneQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    back: { href: focusedCrewSpace.href, label: "Back to Crew launch" },
    initialRecovery: focusedRecoverySample,
    allowedVerbs: ["Answered"],
  },
};

export const RecoveryPagePhone: Story = {
  name: "Phone · standalone retry recovery",
  args: {
    ...RecoveryPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TaskDrawer: Story = {
  name: "Request drawer · pending Question",
  args: {
    variant: "drawer",
    phone: false,
    request: focusedTaskQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    allowedVerbs: ["Answered"],
  },
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    await expect(await body.findByRole("dialog")).toBeVisible();
    await userEvent.click(
      await body.findByRole("button", { name: /Send the email alone/i }),
    );
    await expect(
      await body.findByRole("button", { name: "Undo" }),
    ).toBeVisible();
  },
};

export const TaskDrawerPhone: Story = {
  name: "Phone · request drawer",
  args: {
    ...TaskDrawer.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TaskDrawerApproval: Story = {
  name: "Request drawer · pending Approval",
  args: {
    variant: "drawer",
    phone: false,
    request: focusedTaskApproval,
    actor: focusedScout.actor,
    space: focusedOpsSpace,
    provenance: focusedScout.provenance,
    allowedVerbs: ["Approved", "Declined"],
  },
};

export const TaskDrawerApprovalPhone: Story = {
  name: "Phone · request drawer Approval",
  args: {
    ...TaskDrawerApproval.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TaskDrawerLongApprovalPhone: Story = {
  name: "Phone · request drawer long Approval scroll",
  args: {
    variant: "drawer",
    phone: true,
    request: focusedLongApproval,
    actor: focusedScout.actor,
    space: focusedOpsSpace,
    provenance: focusedScout.provenance,
    allowedVerbs: ["Approved", "Declined"],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TaskDrawerHeld: Story = {
  name: "Request drawer · held pick with Undo",
  args: {
    variant: "drawer",
    phone: false,
    request: focusedTaskQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    initialOutcome: { verb: "Answered", answer: "Link the Crew FAQ" },
    initialHoldMs: 9000,
    allowedVerbs: ["Answered"],
  },
};

export const TaskDrawerHeldPhone: Story = {
  name: "Phone · request drawer held pick with Undo",
  args: {
    ...TaskDrawerHeld.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SpacelessDrawer: Story = {
  name: "Namespace drawer · spaceless request",
  args: {
    variant: "drawer",
    phone: false,
    request: focusedSpacelessQuestion,
    actor: focusedQuill.actor,
    provenance: focusedQuill.provenance,
    allowedVerbs: ["Answered"],
  },
};

export const SpacelessDrawerPhone: Story = {
  name: "Phone · namespace drawer spaceless request",
  args: {
    ...SpacelessDrawer.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

function WithdrawnTypedAnswerStory(
  args: ComponentProps<typeof InteractiveFocusedRequest>,
) {
  const [withdrawn, setWithdrawn] = useState(false);
  return (
    <>
      {!withdrawn && (
        <button
          type="button"
          onClick={() => {
            setWithdrawn(true);
          }}
        >
          Withdraw request
        </button>
      )}
      <InteractiveFocusedRequest
        {...args}
        notice={withdrawn ? focusedWithdrawnNotice : undefined}
        allowedVerbs={withdrawn ? [] : ["Answered"]}
      />
    </>
  );
}

export const WithdrawnWithTypedAnswer: Story = {
  name: "Standalone request page · withdrawn with typed answer",
  render: (args) => <WithdrawnTypedAnswerStory {...args} />,
  args: {
    variant: "page",
    phone: false,
    request: focusedStandaloneQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    back: { href: focusedCrewSpace.href, label: "Back to Crew launch" },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: /Write my own answer/i }),
    );
    await userEvent.type(
      await canvas.findByRole("textbox"),
      focusedRecoverySample.unsentText,
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Withdraw request" }),
    );
    await expect(await canvas.findByText("Request withdrawn")).toBeVisible();
    await expect(
      await canvas.findByText("Not sent from this page"),
    ).toBeVisible();
    await expect(
      canvas.getByText(focusedRecoverySample.unsentText),
    ).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Copy" })).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Send answer" }),
    ).toBeNull();
  },
};
