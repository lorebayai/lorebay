import {
  focusedPendingRelayBatch,
  focusedRelayBatchOutcome,
} from "../../../../sample/focused-request";
import { approvalQuote } from "../../../../sample/proposal-decisions";
import { EnlargedText, world } from "@lorebay/ui/story-data";
import { routePath } from "../../../../routes";
import { expect, fn, waitFor, within } from "storybook/test";
import { useRef, useState } from "react";
import { flushSync } from "react-dom";
import { manyNewWork, newWork, requests } from "../../../../sample/inbox";
import type { Meta, StoryObj } from "@storybook/react-vite";
import type { InboxStoryState } from "../../../../sample/inbox";
import { InboxStory } from "../../../../sample/inbox-story";
import type { Outcome } from "../../../spaces/requests/request";
import { readToEnd } from "../../../../sample/story-read-first";
import { everySurface } from "../../../../sample/frame";
import { claimedChecks } from "../../../../sample/goal-words";
import { SampleRouteScope } from "../../../../sample/sample-destination";

const meta = {
  title: "Spaces/Requests/Waiting on you/Inbox",
  component: InboxStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof InboxStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function scenario(state: InboxStoryState, phone = false, name?: string): Story {
  return {
    name,
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Default = {
  ...scenario("default"),
  name: "Waiting on you, every kind",
};

export const DefaultPhone = {
  ...scenario("default", true),
  tags: ["rtl"],
  name: "Waiting on you on a phone, every kind",
};

export const LargeTextPhone: Story = {
  ...scenario("default", true),
  name: "Waiting on you large text on a phone",
  render: (args) => (
    <EnlargedText>
      <InboxStory {...args} />
    </EnlargedText>
  ),
};

export const NewForYou: Story = {
  name: "New for you",
  args: { state: "default", newWork },
};

export const NewForYouPhone: Story = {
  ...scenario("default", true),
  name: "New for you on a phone",
  args: { state: "default", phone: true, newWork },
};

export const NewForYouNothingWaiting: Story = {
  name: "New for you with nothing waiting",
  args: { state: "empty", newWork },
};

export const NewForYouNothingWaitingPhone: Story = {
  ...scenario("empty", true),
  name: "New for you with nothing waiting on a phone",
  args: { state: "empty", phone: true, newWork },
};

export const NewForYouMany: Story = {
  name: "New for you with 30 results",
  args: { state: "one-question", newWork: manyNewWork },
};

export const NewForYouManyPhone: Story = {
  ...scenario("one-question", true),
  name: "New for you with 30 results on a phone",
  args: { state: "one-question", phone: true, newWork: manyNewWork },
};

export const NewForYouShowAll: Story = {
  name: "New for you, then show all",
  args: { state: "one-question", newWork: manyNewWork },
  play: async ({ canvas, userEvent }) => {
    const results = () =>
      within(
        canvas.getByRole("region", { name: /^New for you$/u }),
      ).getAllByRole("listitem");
    await expect(results()).toHaveLength(3);
    canvas.getByRole("button", { name: "Show all 30" }).focus();
    await userEvent.keyboard("{Enter}");
    await expect(results()).toHaveLength(30);
    await expect(results()[3]).toContainElement(
      document.activeElement as HTMLElement,
    );
    await userEvent.click(canvas.getByRole("tab", { name: "All" }));
    await userEvent.click(canvas.getByRole("tab", { name: /Waiting on you/ }));
    await expect(results()).toHaveLength(30);
  },
};

export const Held = { ...scenario("held"), name: "Held pick" };

export const HeldPhone = {
  ...scenario("held", true),
  name: "Held pick · phone",
};

export const UndoOffline = {
  ...scenario("undo-offline"),
  name: "Held pick · Undo offline",
};

export const UndoOfflinePhone = {
  ...scenario("undo-offline", true),
  name: "Held pick · Undo offline · phone",
};

export const DecisionNotReceived = {
  ...scenario("decision-not-received"),
  name: "Decision did not arrive",
};

export const DecisionNotReceivedPhone = {
  ...scenario("decision-not-received", true),
  name: "Decision did not arrive · phone",
};

export const AnswerUnknown = {
  ...scenario("answer-unknown"),
  name: "Checking decision",
};

export const AnswerUnknownPhone = {
  ...scenario("answer-unknown", true),
  name: "Checking decision · phone",
};

export const DecisionUnverifiable: Story = {
  ...scenario("decision-unverifiable"),
  name: "Decision could not be checked",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByText(
        "Lorebay couldn’t check whether your decision was recorded.",
      ),
    ).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Reload to see it." }),
    ).toBeVisible();
  },
};

export const DecisionUnverifiablePhone: Story = {
  ...DecisionUnverifiable,
  ...scenario("decision-unverifiable", true),
  name: "Decision could not be checked · phone",
};

export const DecisionRefused = {
  ...scenario("decision-refused"),
  name: "Decision refused",
};

export const DecisionRefusedPhone = {
  ...scenario("decision-refused", true),
  name: "Decision refused · phone",
};

export const Lost = { ...scenario("lost"), name: "Lost pick" };

export const LostPhone = {
  ...scenario("lost", true),
  name: "Lost pick · phone",
};

export const ResolvedElsewhere = {
  ...scenario("resolved-elsewhere"),
  name: "Resolved in place",
};

export const ResolvedElsewherePhone = {
  ...scenario("resolved-elsewhere", true),
  name: "Resolved in place · phone",
};

export const Folds = { ...scenario("folds"), name: "Folds · 12 questions" };

export const FoldsPhone = {
  ...scenario("folds", true),
  name: "Folds · 12 questions · phone",
};

export const AgentOpen = {
  ...scenario("agent-open"),
  name: "Harbor · 7 open",
};

export const AgentOpenPhone = {
  ...scenario("agent-open", true),
  name: "Harbor · 7 open · phone",
};

export const Newcomer = {
  ...scenario("newcomer"),
  name: "Fold · not viewed",
};

export const NewcomerPhone = {
  ...scenario("newcomer", true),
  name: "Fold · not viewed · phone",
};

export const Busy = { ...scenario("busy"), name: "Busy · 60 requests" };

export const BusyPhone = {
  ...scenario("busy", true),
  name: "Busy · 60 requests · phone",
};

export const BusyMax = {
  ...scenario("busy-max"),
  name: "Busy · 99+ requests",
};

export const BusyMaxPhone = {
  ...scenario("busy-max", true),
  name: "Busy · 99+ requests · phone",
};

export const Filtered = {
  ...scenario("filtered"),
  name: "Waiting · filtered",
};

export const FilteredPhone = {
  ...scenario("filtered", true),
  name: "Waiting · filtered · phone",
};

export const NoResults = {
  ...scenario("no-results"),
  name: "Waiting · no filter matches",
};

export const NoResultsPhone = {
  ...scenario("no-results", true),
  name: "Waiting · no filter matches · phone",
};

export const Empty = {
  ...scenario("empty"),
  name: "Nothing is waiting on you",
};

export const EmptyPhone = {
  ...scenario("empty", true),
  name: "Nothing is waiting on you · phone",
};

export const EmptyWithResolved = {
  ...scenario("empty-resolved"),
  name: "Nothing is waiting on you · with resolved",
};

export const EmptyWithResolvedPhone = {
  ...scenario("empty-resolved", true),
  name: "Nothing is waiting on you · with resolved · phone",
};

export const WaitingOnly = {
  ...scenario("first-run"),
  args: { state: "first-run", allTab: false },
  name: "Waiting on you without tabs",
} satisfies Story;

export const WaitingOnlyPhone = {
  ...scenario("first-run", true),
  args: { state: "first-run", phone: true, allTab: false },
  name: "Waiting on you without tabs · phone",
} satisfies Story;

export const FirstRun = { ...scenario("first-run"), name: "First run" };

export const FirstRunPhone = {
  ...scenario("first-run", true),
  name: "First run · phone",
};

export const PickError = {
  ...scenario("pick-error"),
  name: "Pick failed to record",
};

export const PickErrorPhone = {
  ...scenario("pick-error", true),
  name: "Pick failed to record · phone",
};

export const Resolved = { ...scenario("resolved"), name: "Resolved today" };

export const ResolvedPhone = {
  ...scenario("resolved", true),
  name: "Resolved today · phone",
};

export const Receipt = {
  ...scenario("receipt"),
  name: "Resolved",
};

export const ReceiptPhone = {
  ...scenario("receipt", true),
  name: "Resolved on a phone",
};

export const RecordedByAgents = {
  ...scenario("relayed"),
  name: "Recorded by agents",
};

export const RecordedByAgentsPhone = {
  ...scenario("relayed", true),
  name: "Recorded by agents on a phone",
};

export const RecordedByAgentsEmpty = {
  ...scenario("relayed-empty"),
  name: "Recorded by agents · empty",
};

export const RecordedByAgentsEmptyPhone = {
  ...scenario("relayed-empty", true),
  name: "Recorded by agents · empty on a phone",
};

export const TakenBack = { ...scenario("taken-back"), name: "Taken back" };

export const TakenBackPhone = {
  ...scenario("taken-back", true),
  name: "Taken back · phone",
};

export const NotMeEffects = {
  ...scenario("not-me-effects"),
  name: "Not me with effects",
};

export const NotMeEffectsPhone = {
  ...scenario("not-me-effects", true),
  name: "Not me with effects on a phone",
};

export const AlsoDecide = {
  ...scenario("also-decide"),
  name: "You can also decide",
};

export const AlsoDecidePhone = {
  ...scenario("also-decide", true),
  name: "You can also decide · phone",
};

export const RequestMenu = {
  ...scenario("request-menu"),
  name: "Request · more actions",
};

export const RequestMenuPhone = {
  ...scenario("request-menu", true),
  name: "Request · more actions · phone",
};

export const Decision = { ...scenario("decision"), name: "Approval" };

export const DecisionPhone = {
  ...scenario("decision", true),
  name: "Approval · phone",
};

const launchArtworkDownload = new URL(
  "../../../../sample/task-assets/launch-artwork.zip",
  import.meta.url,
).href;

export const ApprovalDownload: Story = {
  ...scenario("decision", false, "Approval with a downloadable attachment"),
  args: {
    state: "decision",
    request: {
      question: "Send the launch artwork to the printer?",
      approval: {
        values: [{ name: "Destination", value: "Tidewater Print" }],
        file: {
          id: "launch-artwork",
          versionId: "launch-artwork-v1",
          versionNumber: 1,
          name: "launch-artwork.zip",
          sizeBytes: 18728,
          downloadHref: launchArtworkDownload,
        },
      },
    },
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const download = await page.findByRole("link", { name: "Download" });
    await expect(download).toHaveAttribute("href", launchArtworkDownload);
    await expect(page.getByText("launch-artwork.zip")).toBeVisible();
  },
};

export const ApprovalDownloadPhone: Story = {
  ...ApprovalDownload,
  name: "Approval with a downloadable attachment · phone",
  args: { ...ApprovalDownload.args, state: "decision", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AlreadyHolds = {
  ...scenario("already-holds"),
  name: "Approval · nothing left to change",
};

export const AlreadyHoldsPhone = {
  ...scenario("already-holds", true),
  name: "Approval · nothing left to change · phone",
};

export const ResultReview = {
  ...scenario("result-review"),
  name: "Result review",
};

export const ResultReviewPhone = {
  ...scenario("result-review", true),
  name: "Result review · phone",
};

export const KnowledgeReview = {
  ...scenario("knowledge-review"),
  name: "Knowledge review",
};

export const KnowledgeReviewPhone = {
  ...scenario("knowledge-review", true),
  name: "Knowledge review · phone",
};

export const StepUp = { ...scenario("step-up"), name: "Step-up approval" };

export const StepUpPhone = {
  ...scenario("step-up", true),
  name: "Step-up approval · phone",
};

export const Refused = { ...scenario("refused"), name: "Decision refused" };

export const RefusedPhone = {
  ...scenario("refused", true),
  name: "Decision refused · phone",
};

export const GoalAchieved = {
  ...scenario("goal-achieved"),
  name: "Goal · confirm achieved",
};

export const GoalAchievedPhone = {
  ...scenario("goal-achieved", true),
  name: "Goal · confirm achieved · phone",
};

export const GoalOffered = {
  ...scenario("goal-offered"),
  name: "Goal · offered ownership",
};

export const GoalOfferedPhone = {
  ...scenario("goal-offered", true),
  name: "Goal · offered ownership · phone",
};

export const GoalBlocked = {
  ...scenario("goal-blocked"),
  name: "Goal · blocked on you",
};

export const GoalBlockedPhone = {
  ...scenario("goal-blocked", true),
  name: "Goal · blocked on you · phone",
};

export const AskBefore = {
  ...scenario("ask-before"),
  name: "Approval · Ask before",
};

export const NoTarget = {
  ...scenario("no-target"),
  name: "Question · no target",
};

export const NoTargetPhone = {
  ...scenario("no-target", true),
  name: "Question · no target · phone",
};

export const AskBeforePhone = {
  ...scenario("ask-before", true),
  name: "Approval · Ask before · phone",
};

export const WritingAnswer = {
  ...scenario("writing-answer"),
  name: "Write my own answer",
};

export const WritingAnswerPhone = {
  ...scenario("writing-answer", true),
  name: "Write my own answer · phone",
};

export const WrittenAnswer = {
  ...scenario("written-answer"),
  name: "Written answer recorded",
};

export const WrittenAnswerPhone = {
  ...scenario("written-answer", true),
  name: "Written answer recorded · phone",
};

export const SpaceOnlyAnswerPhone: Story = {
  ...scenario("written-answer", true),
  name: "Answered question about a space · phone",
  args: {
    state: "written-answer",
    phone: true,
    request: { target: { ...requests[0].target, spaceOnly: true } },
  },
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "More actions" }),
    );
    await expect(
      await page.findByRole("menuitem", { name: "Crew launch" }),
    ).toBeVisible();
    await userEvent.keyboard("{Escape}");
  },
};

export const DecliningApproval = {
  ...scenario("declining-approval"),
  name: "Decline approval form",
};

export const DecliningApprovalPhone = {
  ...scenario("declining-approval", true),
  name: "Decline approval form · phone",
};

export const ApprovalApproved = {
  ...scenario("approval-approved"),
  name: "Approval recorded",
};

export const ApprovalApprovedPhone = {
  ...scenario("approval-approved", true),
  name: "Approval recorded · phone",
};

export const ApprovalDeclined = {
  ...scenario("approval-declined"),
  name: "Approval declined",
};

export const ApprovalDeclinedPhone = {
  ...scenario("approval-declined", true),
  name: "Approval declined · phone",
};

export const DecliningKnowledge = {
  ...scenario("declining-knowledge"),
  name: "Decline Knowledge change form",
};

export const DecliningKnowledgePhone = {
  ...scenario("declining-knowledge", true),
  name: "Decline Knowledge change form · phone",
};

export const KnowledgeApproved = {
  ...scenario("knowledge-approved"),
  name: "Knowledge changes approved",
};

export const KnowledgeApprovedPhone = {
  ...scenario("knowledge-approved", true),
  name: "Knowledge changes approved · phone",
};

export const KnowledgeDeclined = {
  ...scenario("knowledge-declined"),
  name: "Knowledge changes declined",
};

export const KnowledgeDeclinedPhone = {
  ...scenario("knowledge-declined", true),
  name: "Knowledge changes declined · phone",
};

export const KnowledgeMixed = {
  ...scenario("knowledge-mixed"),
  name: "Knowledge changes approved and declined",
};

export const KnowledgeMixedPhone = {
  ...scenario("knowledge-mixed", true),
  name: "Knowledge changes approved and declined · phone",
};

export const RequestingResultChanges = {
  ...scenario("requesting-result-changes"),
  name: "Request result changes form",
};

export const RequestingResultChangesPhone = {
  ...scenario("requesting-result-changes", true),
  name: "Request result changes form · phone",
};

export const RequestingResultChangesGone = {
  ...scenario("requesting-result-changes-gone"),
  name: "Request result changes form, agent gone",
};

export const RequestingResultChangesGonePhone = {
  ...scenario("requesting-result-changes-gone", true),
  name: "Request result changes form, agent gone on a phone",
};

export const DecliningResult = {
  ...scenario("declining-result"),
  name: "Decline result form",
};

export const DecliningResultPhone = {
  ...scenario("declining-result", true),
  name: "Decline result form · phone",
};

export const RecordResultChanges: Story = {
  ...scenario("requesting-result-changes"),
  name: "Request changes on a result",
  args: {
    state: "requesting-result-changes",
    onDecisionAttempt: fn(),
  },
  play: async ({ args, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const reason = "Link the approval.";
    await userEvent.type(
      page.getByRole("textbox", { name: "What should change?" }),
      reason,
    );
    await userEvent.click(page.getByRole("button", { name: "Send changes" }));
    await expect(args.onDecisionAttempt).toHaveBeenCalledWith(
      expect.objectContaining({ id: "R-35" }),
      expect.objectContaining({ operation: "return_task" }),
      reason,
      expect.objectContaining({ reason }),
    );
  },
};

export const ResultAccepted = {
  ...scenario("result-accepted"),
  name: "Result accepted",
};

export const ResultAcceptedPhone = {
  ...scenario("result-accepted", true),
  name: "Result accepted · phone",
};

export const ResultChangesRequested = {
  ...scenario("result-changes-requested"),
  name: "Result changes requested",
};

export const ResultChangesRequestedPhone = {
  ...scenario("result-changes-requested", true),
  name: "Result changes requested · phone",
};

export const ResultDeclined = {
  ...scenario("result-declined"),
  name: "Result declined",
};

export const ResultDeclinedPhone = {
  ...scenario("result-declined", true),
  name: "Result declined · phone",
};

export const KeepingGoalOpen = {
  ...scenario("keeping-goal-open"),
  name: "Not yet form",
};

export const KeepingGoalOpenPhone = {
  ...scenario("keeping-goal-open", true),
  name: "Not yet form · phone",
};

export const GoalConfirmed = {
  ...scenario("goal-confirmed"),
  name: "Goal confirmed achieved",
};

export const GoalConfirmedPhone = {
  ...scenario("goal-confirmed", true),
  name: "Goal confirmed achieved · phone",
};

export const GoalNotYet: Story = {
  ...scenario("goal-not-yet"),
  name: "Goal left open",
  play: async ({ canvas }) => {
    const sentences = canvas.getAllByText(
      sentence(
        "You said not yet: “Northlight still needs a release.” · on the web",
      ),
    );
    // The row and the pane both give the whole sentence, with the reason isolated.
    await expect(sentences).toHaveLength(2);
    for (const drawn of sentences)
      await expect(drawn.querySelector("bdi")).toHaveTextContent(
        "Northlight still needs a release.",
      );
  },
};

export const GoalNotYetPhone = {
  ...scenario("goal-not-yet", true),
  name: "Goal left open · phone",
};

export const OwnershipAccepted = {
  ...scenario("ownership-accepted"),
  name: "Goal ownership accepted",
};

export const OwnershipAcceptedPhone = {
  ...scenario("ownership-accepted", true),
  name: "Goal ownership accepted · phone",
};

export const OwnershipDeclined = {
  ...scenario("ownership-declined"),
  name: "Goal ownership declined",
};

export const OwnershipDeclinedPhone = {
  ...scenario("ownership-declined", true),
  name: "Goal ownership declined · phone",
};

export const GoalUnblocked = {
  ...scenario("goal-unblocked"),
  name: "Goal unblocked",
};

export const GoalUnblockedPhone = {
  ...scenario("goal-unblocked", true),
  name: "Goal unblocked · phone",
};

function DepartingInbox() {
  const [departed, setDeparted] = useState(false);
  const [calls, setCalls] = useState<readonly string[]>([]);
  const callsStarted = useRef(0);
  const [beforeDeparture, setBeforeDeparture] = useState<number>();
  return (
    <div
      onClick={(event) => {
        if (
          !(event.target instanceof Element) ||
          !event.target.closest("[data-answer-option]")
        )
          return;
        flushSync(() => {
          setBeforeDeparture(callsStarted.current);
          setDeparted(true);
        });
      }}
    >
      {!departed && (
        <InboxStory
          state="default"
          initialRequest="R-31"
          onDecisionAttempt={(subject, binding, answer) => {
            callsStarted.current += 1;
            setCalls((current) => [
              ...current,
              `${subject.namespaceId} · ${subject.spaceId ?? ""} · ${subject.id} · ${binding.targetId ?? ""} · ${String(binding.version)} · ${answer}`,
            ]);
          }}
        />
      )}
      <output aria-label="Inbox departures">
        {departed ? "Inbox closed" : "Inbox open"}
      </output>
      <output aria-label="Calls before departure">{beforeDeparture}</output>
      <output aria-label="Accepted answer">{calls.join("\n")}</output>
    </div>
  );
}

export const AcceptedAnswerSurvivesUnmount: Story = {
  ...scenario("default", false, "Accepted answer survives leaving Inbox"),
  render: () => <DepartingInbox />,
  play: async ({ canvas, userEvent }) => {
    const answer = canvas.getByRole("button", {
      name: /Use the Rule as written/i,
    });
    await expect(answer).toBeEnabled();
    await userEvent.click(answer);
    await expect(canvas.getByLabelText("Inbox departures")).toHaveTextContent(
      "Inbox closed",
    );
    await expect(
      canvas.getByLabelText("Calls before departure"),
    ).toHaveTextContent(/^0$/);
    await expect(canvas.getByLabelText("Accepted answer")).toHaveTextContent(
      /^rowanfield · crew · R-31 · R-31 · 1 · Use the Rule as written$/,
    );
  },
};

function FoldedInbox() {
  const [binding, setBinding] = useState<string>();
  return (
    <>
      <InboxStory
        state="folds"
        onDecisionAttempt={(subject, decision) => {
          setBinding(
            [
              subject.spaceId,
              subject.id,
              decision.targetId,
              decision.version,
            ].join(" · "),
          );
        }}
      />
      <output aria-label="Selected request binding">{binding}</output>
    </>
  );
}

export const FoldedRequestAnswer: Story = {
  ...scenario("folds"),
  name: "Answer a folded request",
  render: () => <FoldedInbox />,
  play: async ({ canvas, userEvent }) => {
    const child = await canvas.findByRole("button", {
      name: /translated FAQ/i,
    });
    await userEvent.click(child);
    await expect(
      await canvas.findByRole("heading", { name: /translated FAQ/i }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: /Include it/i }));
    await expect(
      await canvas.findByRole("button", { name: "Undo" }),
    ).toBeVisible();
    await expect(
      canvas.getByLabelText("Selected request binding"),
    ).toHaveTextContent(/^crew · R-F12 · R-F12 · 1$/);
    await userEvent.click(canvas.getByRole("button", { name: "Undo" }));
    await expect(
      await canvas.findByRole("button", { name: /Include it/i }),
    ).toBeEnabled();
  },
};

export const ConfirmResearchGoal: Story = {
  ...scenario("goal-achieved", false, "Confirm the Research goal from Inbox"),
  play: async ({ canvas, userEvent }) => {
    await readToEnd(canvas);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Confirm" }),
    );
    await expect(
      await canvas.findByText(
        (_content, element) =>
          element?.getAttribute("role") === "status" &&
          /confirmed Achieved/i.test(element.textContent),
      ),
    ).toBeVisible();
    const goal = canvas.getByRole("link", { name: "G-2 Q4 customer stories" });
    await expect(goal).toHaveAttribute(
      "href",
      routePath("goal", {
        namespace: world.org.slug,
        space: "research",
        key: "G-2",
      }),
    );
    await userEvent.click(goal);
    await expect(
      await canvas.findByRole("heading", { name: "Q4 customer stories" }),
    ).toBeVisible();
    await expect(
      await canvas.findByText("Achieved", { exact: true }),
    ).toBeVisible();
  },
};

const firstQuestion = requests.find(({ id }) => id === "R-31");

async function openQuestion({
  canvas,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  if (!firstQuestion) throw new Error("Missing the Crew question");
  await userEvent.click(
    await canvas.findByRole("button", {
      name: new RegExp(
        firstQuestion.question.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"),
        "i",
      ),
    }),
  );
}

export const OpenQuestion: Story = {
  ...scenario("default"),
  name: "Waiting on you, questions and results, then open the question",
  play: openQuestion,
};

export const OpenQuestionPhone: Story = {
  ...scenario("default", true),
  name: "Waiting on you on a phone, questions and results, then open the question",
  play: openQuestion,
};

/** Finds a sentence whose isolated values split it across elements. */
function sentence(words: string) {
  return (_: string, element: Element | null) =>
    element?.textContent === words &&
    [...element.children].every((child) => child.textContent !== words);
}

function claimedGoal(
  name: string,
  { checkForms, phone = false }: { checkForms: boolean; phone?: boolean },
): Story {
  const released = new Set(everySurface);
  if (!checkForms) released.delete("goal_check_forms");
  return {
    ...scenario("goal-achieved", phone, name),
    args: {
      state: "goal-achieved",
      phone,
      request: {
        asker: "Quill",
        goalFact: undefined,
        achievement: undefined,
        achievementChecks: claimedChecks,
        requiresStepUp: true,
        stepUpScope: { spaceId: "research" },
        stepUpHref: routePath("request_link", { token: "R-41" }),
      },
    },
    decorators: [
      (Story) => (
        <SampleRouteScope.Provider value={{ released }}>
          <Story />
        </SampleRouteScope.Provider>
      ),
    ],
    play: async ({ canvas }) => {
      await expect(
        canvas.queryByRole("button", { name: "Confirm" }),
      ).toBeNull();
      const handoff = canvas.getByRole("link", {
        name: "Continue to approval",
      });
      await expect(handoff).toBeVisible();
      await expect(handoff).toHaveAttribute(
        "href",
        routePath("request_link", { token: "R-41" }),
      );
    },
  };
}

export const ClaimedWithoutCheckForms = claimedGoal(
  "A goal passed on an agent's word",
  { checkForms: false },
);

export const ClaimedWithoutCheckFormsPhone = claimedGoal(
  "A goal passed on an agent's word · phone",
  { checkForms: false, phone: true },
);

export const ClaimedWithCheckForms = claimedGoal(
  "A goal passed on an agent's word, check forms offered",
  { checkForms: true },
);

export const ClaimedWithCheckFormsPhone = claimedGoal(
  "A goal passed on an agent's word, check forms offered · phone",
  { checkForms: true, phone: true },
);

export const FinishedTaskQuestion: Story = {
  ...scenario("one-question", false, "Question on a finished task"),
  args: {
    state: "one-question",
    request: { blocking: false, taskFinished: true },
  },
};

export const FinishedTaskQuestionPhone: Story = {
  ...scenario("one-question", true, "Question on a finished task · phone"),
  args: {
    state: "one-question",
    phone: true,
    request: { blocking: false, taskFinished: true },
  },
  play: openQuestion,
};

export const DismissLockedWhileUnknown: Story = {
  ...scenario("answer-unknown", false, "Dismiss locked while reply is unknown"),
  args: {
    state: "answer-unknown",
    request: { blocking: false, taskFinished: true },
    onDecisionAttempt: fn(),
  },
  play: async ({ args, canvas, canvasElement, userEvent }) => {
    const pane = within(
      await canvas.findByRole("region", { name: "Selected record" }),
    );
    await expect(
      pane.queryByRole("button", { name: "More request actions" }),
    ).toBeNull();
    await expect(
      within(canvasElement.ownerDocument.body).queryByRole("menuitem", {
        name: "Dismiss",
      }),
    ).toBeNull();
    const options = pane
      .getAllByRole("button")
      .filter((el) => el.hasAttribute("data-answer-option"));
    await expect(options.length).toBeGreaterThan(0);
    for (const button of options) {
      await expect(button).toHaveAttribute("aria-disabled", "true");
    }
    const heading = await pane.findByRole("heading", { level: 2 });
    heading.focus();
    await expect(heading).toHaveFocus();
    await userEvent.keyboard("1");
    await expect(args.onDecisionAttempt).not.toHaveBeenCalled();
  },
};

export const DismissAvailableBeforeLock: Story = {
  ...scenario("one-question", false, "Dismiss available on finished task"),
  args: {
    state: "one-question",
    request: { blocking: false, taskFinished: true },
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const pane = within(
      await canvas.findByRole("region", { name: "Selected record" }),
    );
    await userEvent.click(
      pane.getByRole("button", { name: "More request actions" }),
    );
    await expect(
      await within(canvasElement.ownerDocument.body).findByRole("menuitem", {
        name: "Dismiss",
      }),
    ).toBeVisible();
  },
};

export const NextSkipsHeldQuestion: Story = {
  ...scenario("default", false, "Next skips held questions"),
  play: async ({ canvas, userEvent }) => {
    const selectedPane = async () =>
      within(await canvas.findByRole("region", { name: "Selected record" }));
    const rows = () =>
      canvas
        .getAllByRole("button")
        .filter((el) => el.hasAttribute("data-queue-row"));
    const second = rows()[1];
    const first = rows()[0];
    if (!second || !first) throw new Error("Expected at least two queue rows");
    await userEvent.click(second);
    const paneB = await selectedPane();
    const optionB = paneB
      .getAllByRole("button")
      .find((el) => el.hasAttribute("data-answer-option"));
    if (!optionB) throw new Error("Expected answer option on second row");
    await userEvent.click(optionB);

    await userEvent.click(first);
    const paneA = await selectedPane();
    const optionA = paneA
      .getAllByRole("button")
      .find((el) => el.hasAttribute("data-answer-option"));
    if (!optionA) throw new Error("Expected answer option on first row");
    await userEvent.click(optionA);

    await userEvent.click(paneA.getByText("Next request", { exact: true }));
    const nextPane = await selectedPane();
    const heading = await nextPane.findByRole("heading", { level: 2 });
    await expect(heading).toHaveTextContent(/signed release form/i);
    await waitFor(async () => {
      await expect(heading).toHaveFocus();
    });
  },
};

const fiveNewWork = manyNewWork.slice(0, 5);
const threeChoiceOptions = [
  { id: "o1", label: "Use the Rule as written", recommended: true },
  { id: "o2", label: "Add a support example first" },
  { id: "o3", label: "Leave it out of the FAQ" },
];
const tenChoiceOptions = [
  { id: "t1", label: "Berlin, at the Oberbaum hall", recommended: true },
  { id: "t2", label: "Copenhagen, with the design school" },
  { id: "t3", label: "Wilhelmshaven-Rüstersiel community center" },
  { id: "t4", label: "Amsterdam, at the partner’s office" },
  { id: "t5", label: "Hamburg, moved to January" },
  { id: "t6", label: "Munich, at the westside workshop" },
  { id: "t7", label: "Rotterdam, near the central hall" },
  { id: "t8", label: "Zurich, with the product group" },
  { id: "t9", label: "Vienna, in the courtyard room" },
  { id: "t10", label: "Online only, recorded for both regions" },
];

export const DrawnInbox: Story = {
  ...scenario("default", false, "Inbox as drawn (5 new, 3 choices)"),
  args: {
    state: "default",
    newWork: fiveNewWork,
    request: {
      options: threeChoiceOptions,
    },
  },
};

export const DrawnInboxPhone: Story = {
  ...scenario("default", true, "Inbox as drawn · phone (5 new, 3 more)"),
  args: {
    state: "default",
    phone: true,
    newWork: fiveNewWork,
    request: {
      options: threeChoiceOptions,
    },
  },
};

export const DrawnLongQuestion: Story = {
  ...scenario("default", false, "Long question as drawn (10 choices)"),
  args: {
    state: "default",
    newWork: fiveNewWork,
    request: {
      asker: "Harbor",
      age: "2 days",
      minutes: 2880,
      question:
        "Which city should host the first customer evening, now that Hamburg can’t take us on December 12?",
      options: tenChoiceOptions,
    },
  },
};

export const DrawnLongQuestionPhone: Story = {
  ...scenario("default", true, "Long question as drawn · phone (10 choices)"),
  args: { ...DrawnLongQuestion.args, state: "default", phone: true },
  async play({ canvas, userEvent }) {
    await userEvent.click(
      await canvas.findByRole("button", {
        name: /Which city should host the first customer evening/u,
      }),
    );
  },
};

export const RelayBatchPending: Story = {
  ...scenario(
    "knowledge-review",
    false,
    "A pending batch with a relayed approval",
  ),
  tags: ["rtl"],
  args: {
    state: "knowledge-review",
    request: {
      question: focusedPendingRelayBatch.question,
      changes: focusedPendingRelayBatch.changes,
      review: focusedPendingRelayBatch.review,
    },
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
  ...scenario(
    "knowledge-review",
    true,
    "A pending batch with a relayed approval on a phone",
  ),
  tags: ["rtl"],
  args: { ...RelayBatchPending.args, phone: true },
};

export const RelayBatchResolved: Story = {
  ...RelayBatchPending,
  tags: ["rtl"],
  name: "A resolved batch with decisions made in chat",
  args: {
    ...RelayBatchPending.args,
    proposalOutcome: focusedRelayBatchOutcome,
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

function DecidedStepInbox() {
  const [outcomes, setOutcomes] = useState<Record<string, Outcome>>({});
  const noop = () => undefined;
  return (
    <InboxStory
      state="default"
      linkedQueue={{
        requests: [requests[0], requests[1], requests[2], requests[4]],
        outcomes,
        heldPicks: {},
        chatHint: noop,
        onUndo: noop,
        onDecision: (s, _b, answer) => {
          const outcome = { verb: "Approved", answer };
          setOutcomes((p) => ({ ...p, [s.id]: outcome }));
          return { outcome };
        },
      }}
    />
  );
}

export const DecidedStepWithJ: Story = {
  ...scenario("default", false, "j steps after a decided request"),
  render: () => <DecidedStepInbox />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const q = () => canvasElement.querySelectorAll("[data-queue-row]");
    await userEvent.keyboard("jj{Enter}");
    await userEvent.click(
      await canvas.findByRole("button", { name: "Approve" }),
    );
    await waitFor(() => expect(q()).toHaveLength(3));
    await userEvent.keyboard("j");
    await waitFor(() => expect(q()[2]).toHaveFocus());
  },
};
