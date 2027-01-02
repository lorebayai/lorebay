import { useTranslations } from "#translator";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { EnlargedText } from "@lorebay/ui/story-data";
import {
  approvalQuote,
  sampleProposalNotMe,
} from "../../../../sample/proposal-decisions";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ComponentProps } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import {
  focusedCrewSpace,
  focusedGateApproval,
  focusedHarbor,
  focusedBatchWithRefusal,
  focusedKnowledgeBatch,
  focusedPendingRelayBatch,
  focusedResolvedRelayBatch,
  focusedRelayBatchOutcome,
  focusedLongKnowledgeBatch,
  lastKnowledgeChange,
  lateKnowledgeChange,
  focusedLongApproval,
  focusedOpsSpace,
  focusedPassedOnQuestion,
  focusedQuill,
  focusedUnsentAnswer,
  focusedRelayedReceipt,
  focusedResearchSpace,
  focusedResolvedOutcome,
  focusedResolvedReceipt,
  focusedScout,
  focusedSpacelessQuestion,
  focusedStaleNotice,
  focusedStaleOutcome,
  focusedStandaloneQuestion,
  focusedTaskApproval,
  focusedTaskQuestion,
  focusedTwoChangeBatch,
  focusedWithdrawnNotice,
} from "../../../../sample/focused-request";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { SampleAppFrame } from "../../../../sample/frame-search";
import { reviewRequests } from "../../../../sample/review-evidence";
import { requiredFixture } from "../../../../sample/required-fixture";
import {
  reviseInStory,
  useStoryRevision,
} from "../../../../sample/story-revision";
import { readToEnd } from "../../../../sample/story-read-first";
import type {
  ClosedQuestion,
  DecisionDetails,
  HeldPick,
  Outcome,
  Receipt,
  Request,
} from "../request";
import {
  FocusedRequestView,
  type FocusedRequestViewProps,
} from "./focused-request-view";

function InteractiveFocusedRequest({
  initialOutcome,
  initialReceipt: receipt,
  initialHoldMs,
  decisionStatus,
  closeWith,
  relayedNotMe = false,
  allowedVerbs = ["Answered", "Approved", "Declined"],
  revision,
  ...props
}: Omit<
  FocusedRequestViewProps,
  "onDecision" | "isDecisionAllowed" | "navigation" | "recovery"
> & {
  initialOutcome?: Outcome;
  initialReceipt?: Receipt;
  initialHoldMs?: number;
  decisionStatus?: "asking" | "refused" | "notReceived";
  /** Closes the question after the story types an answer. */
  closeWith?: ClosedQuestion;
  relayedNotMe?: boolean;
  allowedVerbs?: readonly string[];
  /** What the request reads once the story's play revises it. */
  revision?: Request;
  inspectRevision?: boolean;
}) {
  const t = useTranslations();
  const revised = useStoryRevision();
  const [open, setOpen] = useState(true);
  const [outcome, setOutcome] = useState<Outcome | undefined>(initialOutcome);
  const [takenBack, setTakenBack] = useState(false);
  const [held, setHeld] = useState<HeldPick | undefined>(() =>
    initialHoldMs === undefined
      ? undefined
      : { until: Date.now() + initialHoldMs },
  );
  const note =
    decisionStatus === "asking"
      ? t("web.requests.heldAnswer.asking", { brand: t("brand") })
      : decisionStatus === "refused"
        ? t("web.requests.heldAnswer.refusedFallback")
        : decisionStatus === "notReceived"
          ? t("web.requests.heldAnswer.notReceived")
          : undefined;
  const recovery = note && (
    <OutcomeLine
      outcome={{
        kind: decisionStatus === "asking" ? "pending" : "refused",
        message: note,
      }}
    />
  );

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
      request={(revised && revision) || props.request}
      closedQuestion={revised && closeWith ? closeWith : props.closedQuestion}
      open={props.open ?? open}
      onClose={() => {
        setOpen(false);
        props.onClose?.();
      }}
      navigation={sampleNavigation(sharedFrame)}
      outcome={outcome}
      receipt={shownReceipt}
      held={held}
      actionsSuspended={decisionStatus === "asking"}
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
        !outcome && !held && allowedVerbs.includes(verb)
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

function FramedRequest(
  props: ComponentProps<typeof InteractiveFocusedRequest>,
) {
  return (
    <SampleAppFrame
      {...sharedFrame}
      area="spaces"
      spaceId={props.request.target.spaceId}
      origin={{ phone: props.phone }}
      onNavigate={() => {}}
      onSignOut={() => {}}
      onCreateSpace={() => {}}
      singleKeyShortcuts
      scrollPhoneWorkspace
    >
      <InteractiveFocusedRequest {...props} />
    </SampleAppFrame>
  );
}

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

export const GateApprovalPage: Story = {
  tags: ["rtl"],
  name: "Standalone request page · gate Approval",
  args: { ...ApprovalPage.args, request: focusedGateApproval },
};

export const GateApprovalPagePhone: Story = {
  tags: ["rtl"],
  name: "Phone · standalone gate Approval page",
  args: { ...GateApprovalPage.args, phone: true },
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
    advance: { label: "Back to Inbox", run: () => undefined },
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

export const TakenBackPage: Story = {
  name: "Standalone request page · earlier answer taken back",
  args: {
    ...QuestionPage.args,
    request: {
      ...focusedStandaloneQuestion,
      takenBackDecisions: [
        {
          id: focusedStandaloneQuestion.id,
          words: `${focusedResolvedOutcome.answer} · Taken back by ${focusedHarbor.sponsor} (Not me)`,
        },
      ],
    },
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText(/Taken back by/)).toBeVisible();
  },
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
    closedQuestion: { reason: "withdrawn", asker: focusedHarbor.actor.name },
    advance: { label: "Back to Inbox", run: () => undefined },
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

async function typeThenClose(
  canvasElement: HTMLElement,
  phone: boolean,
  words = focusedUnsentAnswer,
) {
  const canvas = within(canvasElement);
  if (phone) {
    await userEvent.click(
      await canvas.findByRole("button", { name: /More answers/i }),
    );
  }
  const body = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    await body.findByRole("button", { name: /Write another answer/i }),
  );
  await userEvent.click(await body.findByRole("textbox"));
  await userEvent.paste(words);
  reviseInStory();
}

export const ClosedWithdrawnNamed: Story = {
  name: "Question closed while open · withdrawn by asker",
  args: {
    ...QuestionPage.args,
    closeWith: { reason: "withdrawn", asker: focusedHarbor.actor.name },
    advance: {
      label: "Next request",
      run: () => undefined,
      nextTitle: "Which handouts need printing?",
    },
  },
  play: async ({ canvasElement, canvas }) => {
    await typeThenClose(canvasElement, false);
    await expect(
      await canvas.findByRole("heading", {
        name: "Harbor took this request back",
      }),
    ).toBeVisible();
    await expect(canvas.getByText(focusedUnsentAnswer)).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Copy" })).toBeVisible();
    await expect(canvas.queryByRole("button", { name: "Send" })).toBeNull();
    await expect(
      canvas.queryByRole("button", { name: "Try again" }),
    ).toBeNull();
  },
};

export const ClosedWithdrawnNamedPhone: Story = {
  name: "Phone · question closed while open, withdrawn by asker",
  args: { ...ClosedWithdrawnNamed.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement, canvas }) => {
    await typeThenClose(canvasElement, true);
    await expect(
      await canvas.findByRole("heading", {
        name: "Harbor took this request back",
      }),
    ).toBeVisible();
    await expect(canvas.getByText(focusedUnsentAnswer)).toBeVisible();
  },
};

export const ClosedWithdrawnLongLandscape: Story = {
  name: "Landscape phone · copy a long draft from a withdrawn question",
  args: { ...ClosedWithdrawnNamed.args, phone: true },
  globals: { viewport: { value: "phoneLandscape", isRotated: false } },
  play: async ({ canvasElement, canvas }) => {
    const words = Array.from({ length: 18 }, () => focusedUnsentAnswer).join(
      "\n\n",
    );
    await typeThenClose(canvasElement, true, words);
    await waitFor(async () => {
      const draft = canvasElement.querySelector<HTMLElement>(
        "[data-unsent-words] [data-scrollable]",
      );
      await expect(draft?.textContent).toBe(words);
      if (!draft) throw new Error("Expected a scrollable draft");
      const lineHeight = Number.parseFloat(getComputedStyle(draft).lineHeight);
      await expect(draft.clientHeight).toBeGreaterThanOrEqual(3 * lineHeight);
      await expect(draft).toHaveAttribute("data-fade-after");
      await expect(draft.scrollHeight).toBeGreaterThan(draft.clientHeight);
    });
    const copy = canvas.getByRole("button", { name: "Copy" });
    const next = canvas.getByRole("button", { name: "Next request" });
    const hint = canvas.getByText(/^Waiting on you:/u);
    for (const element of [copy, next, hint]) {
      await expect(element).toBeVisible();
      const bounds = element.getBoundingClientRect();
      await expect(bounds.top).toBeGreaterThanOrEqual(0);
      await expect(bounds.bottom).toBeLessThanOrEqual(window.innerHeight);
    }
    const copyBounds = copy.getBoundingClientRect();
    const nextBounds = next.getBoundingClientRect();
    await expect(nextBounds.height).toBe(48);
    await expect(copyBounds.width).toBeLessThan(nextBounds.width);
    await expect(copyBounds.bottom).toBeLessThan(nextBounds.top);
    await expect(nextBounds.bottom).toBeLessThan(
      hint.getBoundingClientRect().top,
    );
    await expect(copy).toHaveAttribute("data-variant", "ghost");
    await expect(next).toHaveAttribute("data-variant", "primary");
  },
};

export const ClosedStale: Story = {
  name: "Question closed while open · no longer needed",
  args: {
    ...QuestionPage.args,
    closeWith: { reason: "stale" },
  },
  play: async ({ canvasElement, canvas }) => {
    await typeThenClose(canvasElement, false);
    await expect(
      await canvas.findByText("This isn’t needed any more."),
    ).toBeVisible();
    await expect(canvas.getByText(focusedUnsentAnswer)).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Copy" })).toBeVisible();
    await expect(canvas.queryByRole("button", { name: "Send" })).toBeNull();
  },
};

export const ClosedDecided: Story = {
  name: "Question closed while open · already answered",
  args: {
    ...QuestionPage.args,
    closeWith: { reason: "decided" },
  },
  play: async ({ canvasElement, canvas }) => {
    await typeThenClose(canvasElement, false);
    await expect(
      await canvas.findByText(/This question was already answered\./i),
    ).toBeVisible();
    await expect(canvas.getByText(focusedUnsentAnswer)).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Copy" })).toBeVisible();
    await expect(canvas.queryByRole("button", { name: "Send" })).toBeNull();
  },
};

export const ClosedNoAccess: Story = {
  name: "Question closed while open · access refused",
  args: {
    ...QuestionPage.args,
    closeWith: { reason: "no-access" },
    advance: { label: "Back to Inbox", run: () => undefined },
  },
  play: async ({ canvasElement, canvas }) => {
    await typeThenClose(canvasElement, false);
    await expect(
      await canvas.findByText(/You don’t have access\./i),
    ).toBeVisible();
    await expect(
      canvas.queryByText(focusedStandaloneQuestion.question),
    ).toBeNull();
    await expect(canvas.getByText(focusedUnsentAnswer)).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Copy" })).toBeVisible();
    await expect(canvas.queryByRole("button", { name: "Send" })).toBeNull();
  },
};

export const ClosedNoAccessPhone: Story = {
  name: "Phone · question closed while open, access refused",
  args: { ...ClosedNoAccess.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement, canvas }) => {
    await typeThenClose(canvasElement, true);
    await expect(
      await canvas.findByText(/You don’t have access\./i),
    ).toBeVisible();
    await expect(
      canvas.queryByText(focusedStandaloneQuestion.question),
    ).toBeNull();
    await expect(canvas.getByText(focusedUnsentAnswer)).toBeVisible();
  },
};

export const RecoveryPage: Story = {
  name: "Standalone request page · checking decision",
  args: {
    variant: "page",
    phone: false,
    request: focusedStandaloneQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
    back: { href: focusedCrewSpace.href, label: "Back to Crew launch" },
    decisionStatus: "asking",
    allowedVerbs: ["Answered"],
  },
};

export const RecoveryPagePhone: Story = {
  name: "Phone · checking decision",
  args: {
    ...RecoveryPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DecisionRefused = {
  ...RecoveryPage,
  name: "Standalone request page · decision refused",
  args: { ...RecoveryPage.args, decisionStatus: "refused" },
} satisfies Story;

export const DecisionNotReceived = {
  ...RecoveryPage,
  name: "Standalone request page · decision did not arrive",
  args: { ...RecoveryPage.args, decisionStatus: "notReceived" },
} satisfies Story;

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
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(async () => {
      await expect(
        page.getByRole("button", { name: "Show the rest" }),
      ).toBeVisible();
    });
    await expect(
      page.queryByRole("button", { name: "Approve" }),
    ).not.toBeInTheDocument();
    await expect(page.queryByText("TP-2026-1048")).not.toBeInTheDocument();
    await expect(page.getByRole("button", { name: "Decline" })).toBeEnabled();
  },
};

export const TaskDrawerLongApprovalReadPhone: Story = {
  name: "Phone · request drawer long Approval after reading details",
  args: TaskDrawerLongApprovalPhone.args,
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const doc = canvasElement.ownerDocument;
    const page = within(doc.body);
    await waitFor(async () => {
      const marker = doc.querySelector("[data-text-end]");
      await expect(marker).toHaveAttribute("data-read-state", "read");
    });
    const showRest = await page.findByRole("button", { name: "Show the rest" });
    await userEvent.click(showRest);
    const sheet = within(
      await page.findByRole("dialog", { name: "See details" }),
    );
    await expect(sheet.getByText("TP-2026-1048")).toBeVisible();
    await expect(sheet.getByText("Budget remaining")).toBeVisible();
    await readToEnd(sheet);
    await userEvent.click(sheet.getByRole("button", { name: "Back" }));
    await waitFor(async () => {
      await expect(
        page.queryByRole("dialog", { name: "See details" }),
      ).not.toBeInTheDocument();
    });
    const approve = await page.findByRole("button", { name: "Approve" });
    await expect(approve).toBeEnabled();
    await waitFor(async () => {
      await expect(approve).toHaveFocus();
    });
  },
};

export const TaskDrawerLongApprovalLargeTextPhone: Story = {
  name: "Phone · request drawer long Approval at 200% text",
  args: TaskDrawerLongApprovalPhone.args,
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <EnlargedText>
      <InteractiveFocusedRequest {...args} />
    </EnlargedText>
  ),
};

export const TaskDrawerNonAmountApprovalPhone: Story = {
  name: "Phone · request drawer non-amount Approval folds metadata",
  args: {
    ...TaskDrawerLongApprovalPhone.args,
    request: {
      ...focusedLongApproval,
      id: "R-15-no-amount",
      targetRequestId: "R-15-no-amount",
      approval: {
        values: (focusedLongApproval.approval?.values ?? []).filter(
          (entry) => entry.name !== "Amount",
        ),
        preview: ["Dispatch 400 Starter launch kits before Friday noon."],
      },
    },
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(async () => {
      await expect(
        page.getByRole("button", { name: "Show the rest" }),
      ).toBeVisible();
    });
    await expect(
      page.getByText("Dispatch 400 Starter launch kits before Friday noon."),
    ).toBeVisible();
    await expect(page.queryByText("TP-2026-1048")).not.toBeInTheDocument();
  },
};

export const LongApprovalPage: Story = {
  name: "Standalone request page · long Approval",
  args: {
    variant: "page",
    phone: false,
    request: focusedLongApproval,
    actor: focusedScout.actor,
    space: focusedOpsSpace,
    provenance: focusedScout.provenance,
    allowedVerbs: ["Approved", "Declined"],
    back: {
      href: focusedOpsSpace.href,
      label: `Back to ${focusedOpsSpace.label}`,
    },
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(async () => {
      await expect(
        page.getByRole("button", { name: "Read the rest" }),
      ).toBeVisible();
    });
    await expect(
      page.queryByRole("button", { name: "Approve" }),
    ).not.toBeInTheDocument();
    await expect(page.getByRole("button", { name: "Decline" })).toBeEnabled();
  },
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

const knowledgeChange: Request = {
  ...focusedTaskApproval,
  ...reviewRequests.oneChange,
  kind: "Review",
};

export const KnowledgeReopened: Story = {
  name: "Standalone request page · Knowledge change reopened",
  args: {
    ...ApprovalPage.args,
    actor: focusedQuill.actor,
    provenance: focusedQuill.provenance,
    space: focusedResearchSpace,
    back: {
      href: focusedResearchSpace.href,
      label: `Back to ${focusedResearchSpace.label}`,
    },
    request: {
      ...focusedKnowledgeBatch,
      question:
        reviewRequests.oneChange.review.proposals[0]?.title ??
        focusedKnowledgeBatch.question,
      review: {
        kind: "knowledge",
        proposals: reviewRequests.oneChange.review.proposals.map(
          (proposal) => ({
            ...proposal,
            takenBackBy: focusedHarbor.sponsor,
          }),
        ),
      },
    },
    knowledgeReview: {
      approve: () => () => undefined,
      decline: () => undefined,
    },
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(page.getByText(/Taken back by/)).toBeVisible();
    const showRest = await page.findByRole("button", { name: "Show the rest" });
    await userEvent.click(showRest);
    await expect(
      await page.findByRole("button", { name: "Approve" }),
    ).toBeEnabled();
  },
};

export const KnowledgeReopenedPhone: Story = {
  ...KnowledgeReopened,
  name: "Phone · Knowledge change reopened",
  args: { ...KnowledgeReopened.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const KnowledgeRevisedWhileOpen: Story = {
  name: "Standalone request page · Knowledge change revised while open",
  args: {
    ...ApprovalPage.args,
    request: knowledgeChange,
    knowledgeReview: {
      approve: () => () => undefined,
      decline: () => () => undefined,
    },
    revision: {
      ...knowledgeChange,
      review: {
        kind: "knowledge",
        proposals: reviewRequests.oneChange.review.proposals.map(
          (proposal) => ({
            ...proposal,
            revised_at: new Date().toISOString(),
            change: {
              ...proposal.change,
              hash: "revised",
              difference: ["{+Refunds start the week after.+}"],
            },
          }),
        ),
      },
    },
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await page.findByText(/when finance approves/);
    reviseInStory();
    const show = await page.findByRole("button", {
      name: "Show the new version",
    });
    await expect(page.getByText(/when finance approves/)).toBeInTheDocument();
    await expect(
      await page.findByRole("button", { name: "Approve" }),
    ).toBeDisabled();
    await userEvent.click(show);
    await expect(await page.findByText(/the week after/)).toBeInTheDocument();
  },
};

export const KnowledgeBatchRevisedWhileDeclining: Story = {
  name: "Standalone request page · Knowledge batch revised while declining",
  render: (args) => <FramedRequest {...args} />,
  args: {
    ...ApprovalPage.args,
    request: focusedLongKnowledgeBatch,
    inspectRevision: false,
    knowledgeReview: {
      approve: () => () => undefined,
      decline: () => () => undefined,
    },
    revision: {
      ...focusedLongKnowledgeBatch,
      review: {
        kind: "knowledge",
        proposals: focusedLongKnowledgeBatch.review.proposals.map((proposal) =>
          proposal.id === lateKnowledgeChange.id ||
          proposal.id === lastKnowledgeChange.id
            ? {
                ...proposal,
                revised_at: new Date().toISOString(),
                change: {
                  ...proposal.change,
                  hash: "revised",
                  difference: ["{+Refunds start the week after.+}"],
                },
              }
            : proposal,
        ),
      },
    },
  },
  async play({ args, canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const batchTrigger = canvasElement.ownerDocument.querySelector<HTMLElement>(
      "[data-decline-remaining]",
    );
    if (!batchTrigger) throw new Error("No batch Decline button found");
    await userEvent.click(batchTrigger);
    const dialog = within(await page.findByRole("dialog"));
    const backdrop = canvasElement.ownerDocument.querySelector(
      '[data-slot="dialog-backdrop"]',
    );
    if (!backdrop) throw new Error("No batch Decline backdrop found");
    await expect(backdrop.getBoundingClientRect().width).toBeCloseTo(
      canvasElement.ownerDocument.documentElement.clientWidth,
      0,
    );
    await userEvent.type(await dialog.findByRole("textbox"), "Already covered");
    reviseInStory();
    const show = await dialog.findByRole("button", {
      name: "Show the new version",
    });
    await expect(
      dialog.getByText(lateKnowledgeChange.title, { exact: false }),
    ).toBeVisible();
    await expect(
      dialog.getByText(lastKnowledgeChange.title, { exact: false }),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Decline 10 changes" }),
    ).toBeDisabled();
    await expect(dialog.getByRole("textbox")).toHaveValue("Already covered");
    if (args.inspectRevision) return;
    await userEvent.click(show);
    const change = await page.findByRole("button", {
      name: lateKnowledgeChange.title,
    });
    await waitFor(async () => {
      await expect(change).toHaveFocus();
      const { top, bottom } = change.getBoundingClientRect();
      await expect(Math.ceil(top)).toBeGreaterThanOrEqual(0);
      await expect(Math.floor(bottom)).toBeLessThanOrEqual(
        canvasElement.ownerDocument.documentElement.clientHeight,
      );
    });
    await expect(
      canvasElement.ownerDocument.querySelector("[data-decline-remaining]"),
    ).toBeEnabled();
  },
};

export const PassedOnPage: Story = {
  name: "Standalone request page · passed on after departure",
  args: {
    variant: "page",
    phone: false,
    request: focusedPassedOnQuestion,
    actor: focusedHarbor.actor,
    space: focusedCrewSpace,
    provenance: focusedHarbor.provenance,
  },
};

export const PassedOnPagePhone: Story = {
  name: "Phone · standalone passed on after departure",
  args: {
    ...PassedOnPage.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongApprovalPageJaPhone: Story = {
  name: "Phone · standalone request page · long Japanese approval",
  args: {
    ...LongApprovalPage.args,
    phone: true,
    request: {
      ...focusedLongApproval,
      question: "クルー空間の名前と説明を更新しますか？".repeat(2),
      approval: {
        values: [
          {
            name: "新しい名前",
            value: "全社運用管理および製品発売準備空間".repeat(5),
          },
          {
            name: "説明",
            value:
              "各チームの承認手順と記録をまとめて管理するための空間です。".repeat(
                4,
              ),
          },
          ...(focusedLongApproval.approval?.values ?? []),
        ],
      },
    },
    space: {
      ...focusedOpsSpace,
      label: "クルー運営".repeat(4),
    },
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ApprovalArabicPhone: Story = {
  name: "Phone · request drawer · long Arabic approval",
  args: {
    ...TaskDrawerLongApprovalPhone.args,
    request: {
      ...focusedLongApproval,
      question:
        "هل نوافق على فاتورة الطباعة لشهر أكتوبر رقم TP-2026-1048 مع الشحن السريع وإرسال النسخة النهائية؟",
    },
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const batchChoices = focusedBatchWithRefusal.review.proposals;

async function submitBatchDecline(canvas: HTMLElement, count: number) {
  const trigger = canvas.querySelector<HTMLElement>("[data-decline-remaining]");
  if (!trigger) throw new Error("No batch Decline button found");
  await userEvent.click(trigger);
  const page = within(canvas.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("button", {
      name: `Decline ${String(count)} changes`,
    }),
  );
}

export const KnowledgeBatchDeclineStopped: Story = {
  name: "Batch decline stops partway through",
  render: (args) => <FramedRequest {...args} />,
  args: {
    ...ApprovalPage.args,
    request: focusedBatchWithRefusal,
    knowledgeReview: {
      approve: () => undefined,
      decline: (id) => () => {
        if (id === batchChoices[0]?.id) return Promise.resolve(true);
        reviseInStory();
        return Promise.resolve(false);
      },
    },
    revision: {
      ...focusedBatchWithRefusal,
      review: {
        kind: "knowledge",
        proposals: batchChoices.map((proposal, index) =>
          index === 0
            ? { ...proposal, state: "declined" }
            : index === 1
              ? { ...proposal, state: "approved" }
              : proposal,
        ),
      },
    },
  },
  async play({ canvas, canvasElement }) {
    await submitBatchDecline(canvasElement, 4);
    const notice = await canvas.findByText(/Already approved:/);
    const approved = requiredFixture(batchChoices[1], "approved change");
    const waiting = batchChoices
      .slice(2)
      .map(({ title }) => `\u2068${title}\u2069`)
      .join(" and ");
    await expect(notice).toHaveTextContent("1 change was declined.");
    await expect(notice).toHaveTextContent(
      `Already approved: \u2068${approved.title}\u2069.`,
    );
    await expect(notice).toHaveTextContent(`Still waiting: ${waiting}.`);
  },
};

export const KnowledgeBatchDeclineThenApproved: Story = {
  name: "Batch decline stops at an already approved change",
  render: (args) => <FramedRequest {...args} />,
  args: {
    ...ApprovalPage.args,
    request: focusedTwoChangeBatch,
    knowledgeReview: {
      approve: () => undefined,
      decline: (id) => () => Promise.resolve(id === batchChoices[0]?.id),
    },
    revision: {
      ...focusedTwoChangeBatch,
      review: {
        kind: "knowledge",
        proposals: focusedTwoChangeBatch.review.proposals.map(
          (proposal, index) => ({
            ...proposal,
            state: index === 0 ? "declined" : "approved",
          }),
        ),
      },
    },
  },
  async play({ canvas, canvasElement }) {
    await submitBatchDecline(canvasElement, 2);
    const approved = requiredFixture(batchChoices[1], "approved change");
    const pending = await canvas.findByText(/Still waiting:/);
    await expect(pending).toHaveTextContent(approved.title);
    await expect(
      canvas.queryByText(/Decline unconfirmed/),
    ).not.toBeInTheDocument();
    reviseInStory();
    const stopped = await canvas.findByText(/Already approved:/);
    await expect(stopped).toHaveTextContent("1 change was declined.");
    await expect(stopped).toHaveTextContent(approved.title);
    await expect(stopped).not.toHaveTextContent("Still waiting:");
  },
};

export const RelayBatchPending: Story = {
  ...ResolvedPage,
  name: "A pending batch with a relayed approval",
  tags: ["rtl"],
  render: (args) => <FramedRequest {...args} />,
  args: {
    ...ResolvedPage.args,
    request: focusedPendingRelayBatch,
    initialOutcome: undefined,
    initialReceipt: undefined,
    proposalNotMe: sampleProposalNotMe,
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByText(approvalQuote, { exact: false }),
    ).toBeVisible();
    await expect(page.getByRole("button", { name: /^Not me$/u })).toBeVisible();
  },
};

export const RelayBatchPendingPhone: Story = {
  ...RelayBatchPending,
  tags: ["rtl"],
  name: "A pending batch with a relayed approval on a phone",
  args: { ...RelayBatchPending.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RelayBatchResolved: Story = {
  ...RelayBatchPending,
  tags: ["rtl"],
  name: "A resolved batch with decisions made in chat",
  args: {
    ...RelayBatchPending.args,
    request: focusedResolvedRelayBatch,
    initialOutcome: focusedRelayBatchOutcome,
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByText(approvalQuote, { exact: false }),
    ).toBeVisible();
    await expect(
      page.getAllByRole("button", { name: /^Not me$/u }),
    ).toHaveLength(2);
  },
};

export const RelayBatchResolvedPhone: Story = {
  ...RelayBatchResolved,
  tags: ["rtl"],
  name: "A resolved batch with decisions made in chat on a phone",
  args: { ...RelayBatchResolved.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
