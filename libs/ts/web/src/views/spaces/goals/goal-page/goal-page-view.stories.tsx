import { expect, userEvent, within } from "storybook/test";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import {
  GoalAddressStory,
  tokenAddress,
} from "../../../../sample/goal-address-story";
import { goalAddress } from "../../../../sample/space-goals";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalStory } from "../../../../sample/goal-story";

const meta = {
  title: "Spaces/Goals/Goal page",
  component: GoalStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof GoalStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  name: "A goal’s page, active",
  args: { state: "default" },
};

export const DefaultPhone: Story = {
  name: "A goal’s page on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Question: Story = {
  name: "Send-date question",
  args: { state: "question" },
};

export const QuestionPhone: Story = {
  name: "Send-date question on a phone",
  args: { state: "question", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Two: Story = { name: "Two requests", args: { state: "two" } };

export const TwoPhone: Story = {
  name: "Two requests · next decision on a phone",
  args: { state: "two", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Three: Story = {
  name: "Three requests · next decision",
  args: { state: "three" },
};

export const ThreePhone: Story = {
  name: "Three requests · next decision on a phone",
  args: { state: "three", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OwnAnswer: Story = {
  name: "Question · write an answer",
  args: { state: "own-answer" },
};

export const OwnAnswerPhone: Story = {
  name: "Question · write an answer on a phone",
  args: { state: "own-answer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AnswerReceipt: Story = {
  name: "Question · answered with Undo",
  args: { state: "answer-receipt" },
};

export const AnswerReceiptPhone: Story = {
  name: "Question · answered with Undo on a phone",
  args: { state: "answer-receipt", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeclinePayment: Story = {
  name: "Approval · add a reason",
  args: { state: "decline-payment" },
};

export const DeclinePaymentPhone: Story = {
  name: "Approval · add a reason on a phone",
  args: { state: "decline-payment", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Result: Story = {
  name: "Result · Crew FAQ and emails",
  args: { state: "result" },
};

export const ResultPhone: Story = {
  name: "Result · Crew FAQ and emails on a phone",
  args: { state: "result", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Knowledge: Story = {
  name: "Knowledge batch · Crew plan limits",
  args: { state: "knowledge" },
};

export const KnowledgePhone: Story = {
  name: "Knowledge batch · Crew plan limits on a phone",
  args: { state: "knowledge", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ProposalDialog: Story = {
  name: "Knowledge proposal",
  args: { state: "proposal-dialog" },
};

export const ProposalDialogPhone: Story = {
  name: "Knowledge proposal on a phone",
  args: { state: "proposal-dialog", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Split: Story = {
  name: "Two requests · Elena and Miles",
  args: { state: "split" },
};

export const SplitPhone: Story = {
  name: "Two requests · Elena and Miles on a phone",
  args: { state: "split", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Miles: Story = {
  name: "Waiting on Miles",
  args: { state: "miles" },
};

export const MilesPhone: Story = {
  name: "Waiting on Miles on a phone",
  args: { state: "miles", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Active: Story = {
  name: "A goal’s page, sections open",
  args: { state: "active" },
};

export const ActivePhone: Story = {
  name: "A goal's page, sections open on a phone",
  args: { state: "active", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MultipleFailures: Story = {
  name: "Off track · two failed checks",
  args: { state: "multiple-failures" },
};

export const MultipleFailuresPhone: Story = {
  name: "Off track · two failed checks on a phone",
  args: { state: "multiple-failures", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnTrack: Story = { name: "On track", args: { state: "on-track" } };

export const OnTrackPhone: Story = {
  name: "On track on a phone",
  args: { state: "on-track", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FirstUpdate: Story = {
  name: "First update due",
  args: { state: "first-update" },
};

export const FirstUpdatePhone: Story = {
  name: "First update due on a phone",
  args: { state: "first-update", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Review: Story = {
  name: "Ready to review",
  args: { state: "review" },
};

export const ReviewPhone: Story = {
  name: "Review checks & confirm on a phone",
  args: { state: "review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Reported: Story = {
  name: "A goal’s page, reported done",
  args: { state: "reported" },
};

export const ReportedPhone: Story = {
  name: "A goal’s page, reported done, on a phone",
  args: { state: "reported", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const New: Story = {
  name: "A goal’s page, no agent yet",
  args: { state: "new" },
};

export const NewPhone: Story = {
  name: "A goal’s page, no agent yet, on a phone",
  args: { state: "new", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewSeveral: Story = {
  name: "Several agents",
  args: { state: "new-several" },
};

export const NewSeveralPhone: Story = {
  name: "New · several agents on a phone",
  args: { state: "new-several", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewNone: Story = {
  name: "Connect your tool",
  args: { state: "new-none" },
};

export const NewNonePhone: Story = {
  name: "New · no connected agent on a phone",
  args: { state: "new-none", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewViewer: Story = {
  name: "Viewer",
  args: { state: "new-viewer" },
};

export const NewViewerPhone: Story = {
  name: "New · Viewer on a phone",
  args: { state: "new-viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Missing: Story = {
  name: "Update missing · Vendor payments",
  args: { state: "missing" },
};

export const MissingPhone: Story = {
  name: "Update missing · Vendor payments on a phone",
  args: { state: "missing", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Risk: Story = {
  name: "At risk · Vendor payments",
  args: { state: "risk" },
};

export const RiskPhone: Story = {
  name: "At risk · Vendor payments on a phone",
  args: { state: "risk", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Blocked: Story = {
  name: "Blocked by your answer",
  args: { state: "blocked" },
};

export const BlockedPhone: Story = {
  name: "Blocked by your answer on a phone",
  args: { state: "blocked", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Ready: Story = {
  name: "A goal’s page, ready to confirm",
  args: { state: "ready" },
};

export const ReadyPhone: Story = {
  name: "A goal’s page, ready to confirm, on a phone",
  args: { state: "ready", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Deferred: Story = {
  name: "After Not yet",
  args: { state: "deferred" },
};

export const DeferredPhone: Story = {
  name: "After Not yet on a phone",
  args: { state: "deferred", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Proposed: Story = {
  name: "A goal’s page, proposed",
  args: { state: "proposed" },
};

export const ProposedPhone: Story = {
  name: "A goal’s page, proposed, on a phone",
  args: { state: "proposed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ProposedDecisionPhone: Story = {
  name: "A proposed goal · decision on a phone",
  args: { state: "proposed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("button", { name: "Approve" }),
    ).toBeInTheDocument();
    await expect(
      await page.findByRole("button", { name: "Edit" }),
    ).toBeInTheDocument();
    await expect(
      await page.findByRole("button", { name: "Decline…" }),
    ).toBeInTheDocument();
  },
};

export const ProposedEditPhone: Story = {
  name: "A proposed goal · Edit on a phone",
  args: { state: "proposed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Edit" }));
    await expect(
      await page.findByRole("dialog", { name: "Edit goal" }),
    ).toBeInTheDocument();
  },
};

export const ProposedOther: Story = {
  name: "Another reader",
  args: { state: "proposed-other" },
};

export const ProposedOtherPhone: Story = {
  name: "Another reader on a phone",
  args: { state: "proposed-other", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Standing: Story = {
  name: "Standing goal",
  args: { state: "standing" },
};

export const StandingPhone: Story = {
  name: "Standing goal on a phone",
  args: { state: "standing", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Achieved: Story = {
  name: "A goal’s page, achieved",
  args: { state: "achieved" },
};

export const AchievedPhone: Story = {
  name: "A goal's page, achieved on a phone",
  args: { state: "achieved", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AchievedOwner: Story = {
  name: "Owner",
  args: { state: "achieved-owner" },
};

export const AchievedOwnerPhone: Story = {
  name: "Achieved · owner may reopen on a phone",
  args: { state: "achieved-owner", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Dropped: Story = { name: "Dropped", args: { state: "dropped" } };

export const DroppedPhone: Story = {
  name: "Dropped on a phone",
  args: { state: "dropped", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Budget: Story = { name: "Over budget", args: { state: "budget" } };

export const BudgetPhone: Story = {
  name: "Over budget on a phone",
  args: { state: "budget", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = {
  name: "No budget, update or work",
  args: { state: "empty" },
};

export const EmptyPhone: Story = {
  name: "No budget, update or work on a phone",
  args: { state: "empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Viewer: Story = {
  name: "Active as a Viewer",
  args: { state: "viewer" },
};

export const ViewerPhone: Story = {
  name: "Viewer on a phone",
  args: { state: "viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ViewerReady: Story = {
  name: "Ready · Viewer",
  args: { state: "viewer-ready" },
};

export const ViewerReadyPhone: Story = {
  name: "Ready · Viewer on a phone",
  args: { state: "viewer-ready", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MemberReady: Story = {
  name: "Ready · space member",
  args: { state: "member-ready" },
};

export const MemberReadyPhone: Story = {
  name: "Ready · space member on a phone",
  args: { state: "member-ready", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Member: Story = {
  name: "Space member",
  args: { state: "member" },
};

export const MemberPhone: Story = {
  name: "Space member on a phone",
  args: { state: "member", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Change: Story = {
  name: "Change waiting",
  args: { state: "change" },
};

export const ChangePhone: Story = {
  name: "Change waiting on a phone",
  args: { state: "change", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Cleared: Story = {
  name: "Cleared by a change",
  args: { state: "cleared" },
};

export const ClearedPhone: Story = {
  name: "Cleared by a change on a phone",
  args: { state: "cleared", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Target: Story = {
  name: "A goal’s page, checks of every kind",
  args: { state: "target" },
};

export const TargetPhone: Story = {
  name: "A goal’s page, checks of every kind, on a phone",
  args: { state: "target", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckPhone: Story = {
  name: "A check on a phone",
  args: { state: "active", phone: true, initialCheck: "C-2" },
  globals: { viewport: { value: "phone", isRotated: false } },
  tags: ["rtl"],
};

export const TargetCheckPhone: Story = {
  name: "A target check on a phone",
  args: { state: "target", phone: true, initialCheck: "C-4" },
  globals: { viewport: { value: "phone", isRotated: false } },
  tags: ["rtl"],
};

export const Judgment: Story = {
  name: "Judgment · named decider",
  args: { state: "judgment" },
};

export const JudgmentPhone: Story = {
  name: "Judgment · named decider on a phone",
  args: { state: "judgment", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Finding: Story = {
  name: "Pass or fail · earlier findings",
  args: { state: "finding" },
};

export const FindingPhone: Story = {
  name: "Pass or fail · earlier findings on a phone",
  args: { state: "finding", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Updates: Story = { name: "Updates", args: { state: "updates" } };

export const UpdatesPhone: Story = {
  name: "Updates on a phone",
  args: { state: "updates", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Work: Story = { name: "Work", args: { state: "work" } };

export const WorkPhone: Story = {
  name: "Work on a phone",
  args: { state: "work", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Details: Story = { name: "Details", args: { state: "details" } };

export const DetailsPhone: Story = {
  name: "Details on a phone",
  args: { state: "details", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DropDialog: Story = {
  name: "Drop a goal",
  args: { state: "drop-dialog" },
};

export const DropDialogPhone: Story = {
  name: "Drop a goal on a phone",
  args: { state: "drop-dialog", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DropPreviewFull: Story = {
  name: "Drop a goal with open requests",
  args: { state: "drop-preview-full" },
};

export const DropPreviewFullPhone: Story = {
  name: "Drop a goal with open requests on a phone",
  args: { state: "drop-preview-full", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DropPreviewEmpty: Story = {
  name: "Drop a goal with no active work",
  args: { state: "drop-preview-empty" },
};

export const DropPreviewEmptyPhone: Story = {
  name: "Drop a goal with no active work on a phone",
  args: { state: "drop-preview-empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DropPreviewError: Story = {
  name: "Drop a goal preview failed",
  args: { state: "drop-preview-error" },
};

export const DropPreviewErrorPhone: Story = {
  name: "Drop a goal preview failed on a phone",
  args: { state: "drop-preview-error", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DropVersionChanged: Story = {
  name: "Drop a goal changed since opened",
  args: { state: "drop-version-changed" },
};

export const DropVersionChangedPhone: Story = {
  name: "Drop a goal changed since opened on a phone",
  args: { state: "drop-version-changed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OfferDialog: Story = {
  name: "Offer a goal to a new owner",
  args: { state: "offer-dialog" },
};

export const OfferDialogPhone: Story = {
  name: "Offer a goal to a new owner on a phone",
  args: { state: "offer-dialog", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RepeatDialog: Story = {
  name: "Make a goal repeat",
  args: { state: "repeat-dialog" },
};

export const RepeatDialogPhone: Story = {
  name: "Make a goal repeat on a phone",
  args: { state: "repeat-dialog", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditDialog: Story = {
  name: "Edit goal",
  args: { state: "edit-dialog" },
};

export const EditGoalPhone: Story = {
  name: "Edit goal on a phone",
  args: { state: "edit-dialog", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditReview: Story = {
  name: "Review goal changes",
  args: { state: "edit-review" },
};

export const EditReviewPhone: Story = {
  name: "Review goal changes on a phone",
  args: { state: "edit-review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditSettings: Story = {
  name: "Edit goal with more settings and check error",
  args: { state: "edit-settings" },
};

export const EditSettingsPhone: Story = {
  name: "Edit goal with more settings and check error on a phone",
  args: { state: "edit-settings", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditStale: Story = {
  name: "Edit goal stale version notice",
  args: { state: "edit-stale" },
};

export const EditStalePhone: Story = {
  name: "Edit goal stale version notice on a phone",
  args: { state: "edit-stale", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const StopDialog: Story = {
  name: "How to stop",
  args: { state: "stop-dialog" },
};

export const StopDialogPhone: Story = {
  name: "How to stop · space member on a phone",
  args: { state: "stop-dialog", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const StopSponsor: Story = {
  name: "How to stop as sponsor",
  args: { state: "stop-sponsor" },
};

export const StopSponsorPhone: Story = {
  name: "How to stop · sponsor on a phone",
  args: { state: "stop-sponsor", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotFound: Story = {
  name: "Goal not found",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Goal not found on a phone",
  args: { state: "not-found", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoAccess: Story = {
  name: "No access",
  args: { state: "no-access" },
};

export const NoAccessPhone: Story = {
  name: "No access on a phone",
  args: { state: "no-access", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = {
  name: "Offline · saved goal",
  args: { state: "offline" },
};

export const OfflinePhone: Story = {
  name: "Offline · saved goal on a phone",
  args: { state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnly: Story = {
  name: "Read-only space",
  args: { state: "read-only" },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only space on a phone",
  args: { state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Worst: Story = {
  name: "Long text and 12 checks",
  args: { state: "worst" },
};

export const WorstPhone: Story = {
  name: "Long text and 12 checks on a phone",
  args: { state: "worst", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstWork: Story = {
  name: "Nine agents",
  args: { state: "worst-work" },
};

export const WorstWorkPhone: Story = {
  name: "Nine agents on a phone",
  args: { state: "worst-work", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstBudget: Story = {
  name: "Million-dollar budget",
  args: { state: "worst-budget" },
};

export const WorstBudgetPhone: Story = {
  name: "Million-dollar budget on a phone",
  args: { state: "worst-budget", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ZeroBudget: Story = {
  name: "Zero-dollar budget",
  args: { state: "zero-budget" },
};

export const ZeroBudgetPhone: Story = {
  name: "Zero-dollar budget on a phone",
  args: { state: "zero-budget", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const StandingDetails: Story = {
  name: "Standing goal Details",
  args: { state: "standing-details" },
};

export const StandingDetailsPhone: Story = {
  name: "Standing goal Details on a phone",
  args: { state: "standing-details", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Pins: Story = { name: "Pin a goal", args: { state: "pins" } };

export const NoComments: Story = {
  name: "No comments yet",
  args: { state: "default", commentCount: 0 },
};

export const TwelveComments: Story = {
  name: "Twelve comments",
  args: { state: "default", commentCount: 12 },
};

export const PinsPhone: Story = {
  name: "Pin a goal on a phone",
  args: { state: "pins", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TwelveCommentsPhone: Story = {
  name: "Twelve comments on a phone",
  args: { state: "default", commentCount: 12, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TokenFinding: Story = {
  name: "Finding through a token",
  render: () => <GoalAddressStory href={tokenAddress} phone={false} />,
};

export const TokenFindingPhone: Story = {
  name: "Finding through a token on a phone",
  render: () => <GoalAddressStory href={tokenAddress} phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddressedSurveyProposal: Story = {
  name: "Addressed partner survey proposal",
  render: () => (
    <GoalAddressStory href={goalAddress("crew", "G-19")} phone={false} />
  ),
};

export const AddressedSurveyProposalPhone: Story = {
  name: "Addressed partner survey proposal on a phone",
  render: () => <GoalAddressStory href={goalAddress("crew", "G-19")} phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddressedWalkthroughProposal: Story = {
  name: "Addressed onboarding walkthrough proposal",
  render: () => (
    <GoalAddressStory href={goalAddress("crew", "G-319")} phone={false} />
  ),
};

export const AddressedWalkthroughProposalPhone: Story = {
  name: "Addressed onboarding walkthrough proposal on a phone",
  render: () => <GoalAddressStory href={goalAddress("crew", "G-319")} phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReviewChange: Story = {
  name: "Review the change",
  args: { state: "change-fresh", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const GiveReason: Story = {
  name: "Give a reason",
  args: { state: "not-yet" },
};

export const StopPromptCopyRefused: Story = {
  name: "Goal stop prompt copy refused",
  args: { state: "stop-sponsor" },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy a stop prompt" }),
    );
    await expect(
      await page.findByLabelText("Stop prompt to copy by hand"),
    ).toHaveTextContent(/Stop work on G-1 .* and report where you left it/u);
  },
};

function copyGoalAction(
  name: string | RegExp,
  value: RegExp,
  menu = false,
): NonNullable<Story["play"]> {
  return async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    if (menu)
      await userEvent.click(
        await page.findByRole("button", { name: "Goal actions" }),
      );
    await userEvent.click(
      await page.findByRole(menu ? "menuitem" : "button", { name }),
    );
    await expect(await page.findByLabelText("Text to copy")).toHaveTextContent(
      value,
    );
  };
}

export const GoalLinkCopyRefused: Story = {
  name: "Goal link copy refused",
  args: { state: "default" },
  beforeEach: refuseClipboard,
  play: copyGoalAction("Copy link", /\/rowanfield\/crew\/goals\/G-1/u, true),
};

export const GoalConditionCopyRefused: Story = {
  name: "Goal done condition copy refused",
  args: { state: "default" },
  beforeEach: refuseClipboard,
  play: copyGoalAction("Copy the done condition", /Plan limits/u, true),
};

export const GoalPursuitPromptCopyRefused: Story = {
  name: "Goal pursuit prompt copy refused",
  args: { state: "new" },
  beforeEach: refuseClipboard,
  play: copyGoalAction(/Copy a prompt for/u, /Work on G-1/u),
};

export const GoalTeammateCopyRefused: Story = {
  name: "Goal teammate link copy refused",
  args: { state: "new-none" },
  beforeEach: refuseClipboard,
  play: copyGoalAction(
    "Copy link to ask a teammate",
    /\/rowanfield\/crew\/goals\/G-1/u,
  ),
};
