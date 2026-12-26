import { storyTranslator } from "../../../../../.storybook/translator";
import { useState } from "react";
import { Button } from "@lorebay/ui/button";
import { sampleStoryWebBase } from "../../../../sample/sample-destination";
import { routePath } from "../../../../routes";
import { sharedFrame } from "../../../../sample/frame";
import { framePerson } from "../../../../sample/space-access";
import { requiredFixture } from "../../../../sample/required-fixture";
import { sampleReader } from "../../../../sample/story-account";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
} from "../../../../sample/space-story-route";
import { useSpaceStorySession } from "../../../../sample/story-session";
import { world } from "@lorebay/ui/story-data";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import { expect, userEvent, waitFor, within } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalLiveStory } from "../../../../sample/goal-live-story";

const meta = {
  title: "Spaces/Live views/Goal live view",
  component: GoalLiveStory,
  parameters: { layout: "fullscreen" },
  args: { state: "after" },
} satisfies Meta<typeof GoalLiveStory>;
export default meta;
type Story = StoryObj<typeof meta>;
function catchUpBrief(state: string, step: number, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    async play({ canvasElement }) {
      const page = within(canvasElement.ownerDocument.body);
      await userEvent.click(await page.findByTestId("catch-up-start"));
      for (let index = 0; index < step; index++) {
        const tour = within(await page.findByTestId("catch-up-tour"));
        await userEvent.click(await tour.findByTestId("catch-up-next"));
      }
    },
  };
}

export const Default: Story = {
  name: "Goal live view",
  args: { state: "after" },
};

export const DefaultPhone: Story = {
  name: "Goal live view on a phone",
  args: { state: "after", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Waiting: Story = {
  name: "Something waits on you",
  args: { state: "waiting" },
};

export const WaitingPhone: Story = {
  name: "Something waits on you on a phone",
  args: { state: "waiting", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Quiet: Story = {
  name: "Nothing waits on you",
  args: { state: "quiet" },
};

export const QuietPhone: Story = {
  name: "Nothing waits on you on a phone",
  args: { state: "quiet", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Overview: Story = {
  name: "Overview zoom",
  args: { state: "overview" },
};

export const OverviewPhone: Story = {
  name: "Overview zoom on a phone",
  args: { state: "overview", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Detail: Story = { name: "Detail", args: { state: "detail" } };

export const DetailPhone: Story = {
  name: "Detail on a phone",
  args: { state: "detail", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Older: Story = {
  name: "An older chapter opened",
  args: { state: "older" },
};

export const OlderPhone: Story = {
  name: "An older chapter opened on a phone",
  args: { state: "older", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Selected: Story = {
  name: "A failed check selected",
  args: { state: "selected" },
};

export const SelectedPhone: Story = {
  name: "A failed check selected on a phone",
  args: { state: "selected", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Task: Story = {
  name: "Task opened from the goal",
  args: { state: "task" },
};

export const TaskPhone: Story = {
  name: "Task opened from the goal on a phone",
  args: { state: "task", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WaitingOther: Story = {
  name: "Waiting on someone else",
  args: { state: "waiting-other" },
};

export const WaitingOtherPhone: Story = {
  name: "Waiting on someone else on a phone",
  args: { state: "waiting-other", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Payment: Story = {
  name: "Payment open",
  args: { state: "payment" },
};

export const PaymentPhone: Story = {
  name: "Payment open on a phone",
  args: { state: "payment", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PaymentGate: Story = {
  name: "Printing gate",
  args: { state: "payment-gate" },
};

export const PaymentGatePhone: Story = {
  name: "Printing gate on a phone",
  args: { state: "payment-gate", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Result: Story = {
  name: "Result review open",
  args: { state: "result" },
};

export const ResultPhone: Story = {
  name: "Result review open on a phone",
  args: { state: "result", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Question: Story = {
  name: "Send-date question with chat hint",
  args: { state: "question" },
};

export const QuestionPhone: Story = {
  name: "Send-date question with chat hint on a phone",
  args: { state: "question", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const HeldPick: Story = {
  name: "Send date held",
  args: { state: "held-pick" },
};

export const HeldPickPhone: Story = {
  name: "Send date held on a phone",
  args: { state: "held-pick", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AnswerRace: Story = {
  name: "Answered elsewhere",
  args: { state: "answer-race" },
};

export const AnswerRacePhone: Story = {
  name: "Answered elsewhere on a phone",
  args: { state: "answer-race", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Fifty: Story = { name: "50 tasks", args: { state: "fifty" } };

export const FiftyPhone: Story = {
  name: "50 tasks on a phone",
  args: { state: "fifty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TwoHundred: Story = {
  name: "Plan at 200 tasks",
  args: { state: "two-hundred" },
};

export const TwoHundredPhone: Story = {
  name: "Plan at 200 tasks on a phone",
  args: { state: "two-hundred", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const HistoryAtScale: Story = {
  name: "200 tasks and 39 chapters",
  args: { state: "history-at-scale" },
};

export const HistoryAtScalePhone: Story = {
  name: "200 tasks and 39 chapters on a phone",
  args: { state: "history-at-scale", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CatchUp: Story = {
  name: "Since you looked",
  args: { state: "catch-up" },
};

export const CatchUpPhone: Story = {
  name: "Catch-up on a phone",
  args: { state: "catch-up", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CatchUpRequest: Story = {
  ...catchUpBrief("catch-up-request", 0),
  name: "Waiting on you",
};

export const CatchUpRequestPhone: Story = {
  ...catchUpBrief("catch-up-request", 0, true),
  name: "Waiting on you on a phone",
};

export const CatchUpChapter: Story = {
  ...catchUpBrief("catch-up-chapter", 3),
  name: "Changed chapter",
};

export const CatchUpChapterPhone: Story = {
  ...catchUpBrief("catch-up-chapter", 3, true),
  name: "Changed chapter on a phone",
};

export const CatchUpException: Story = {
  ...catchUpBrief("catch-up-exception", 5),
  name: "Exception",
};

export const CatchUpExceptionPhone: Story = {
  ...catchUpBrief("catch-up-exception", 5, true),
  name: "Exception on a phone",
};

export const CatchUpNoUpdate: Story = {
  ...catchUpBrief("catch-up-no-update", 0),
  name: "No update since",
};

export const CatchUpNoUpdatePhone: Story = {
  ...catchUpBrief("catch-up-no-update", 0, true),
  name: "No update since on a phone",
};

export const CatchUpAllSeen: Story = {
  name: "All seen",
  args: { state: "catch-up-all-seen" },
};

export const CatchUpAllSeenPhone: Story = {
  name: "Catch Up All Seen on a phone",
  args: { state: "catch-up-all-seen", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CatchUpWorstCase: Story = {
  ...catchUpBrief("catch-up-worst", 3),
  name: "Catch-up with long records",
};

export const CatchUpWorstCasePhone: Story = {
  ...catchUpBrief("catch-up-worst", 3, true),
  name: "Catch-up with long records on a phone",
};

export const AchievementMotion: Story = {
  name: "Achievement",
  args: { state: "achievement-motion" },
};

export const AchievementMotionPhone: Story = {
  name: "Achievement on a phone",
  args: { state: "achievement-motion", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OfflineCached: Story = {
  name: "Offline · saved live view",
  args: { state: "offline-cached" },
};

export const OfflineCachedPhone: Story = {
  name: "Offline · saved live view on a phone",
  args: { state: "offline-cached", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Done: Story = { name: "Reported done", args: { state: "done" } };

export const DonePhone: Story = {
  name: "Reported done on a phone",
  args: { state: "done", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Finished: Story = {
  name: "Finished",
  args: { state: "finished" },
};

export const FinishedPhone: Story = {
  name: "Finished on a phone",
  args: { state: "finished", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ClaimedDone: Story = {
  name: "Confirm with a claimed pass",
  args: { state: "claimed-done" },
};

export const ClaimedDonePhone: Story = {
  name: "Confirm with a claimed pass on a phone",
  args: { state: "claimed-done", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FocusedConfirmation: Story = {
  name: "Confirm achievement",
  args: { state: "confirm-focused" },
};

export const FocusedConfirmationPhone: Story = {
  name: "Confirm achievement on a phone",
  args: { state: "confirm-focused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FocusedClaimedPass: Story = {
  name: "Focused confirmation with a claimed pass",
  args: { state: "claimed-focused" },
};

export const FocusedClaimedPassPhone: Story = {
  name: "Focused confirmation with a claimed pass on a phone",
  args: { state: "claimed-focused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DoneViewer: Story = {
  name: "Reported done · from a member",
  args: { state: "done-viewer" },
};

export const DoneViewerPhone: Story = {
  name: "Reported done · from a member on a phone",
  args: { state: "done-viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Dropped: Story = { name: "Dropped", args: { state: "dropped" } };

export const DroppedPhone: Story = {
  name: "Dropped on a phone",
  args: { state: "dropped", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Reopened: Story = {
  name: "Reopened",
  args: { state: "reopened" },
};

export const ReopenedPhone: Story = {
  name: "Reopened on a phone",
  args: { state: "reopened", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const First: Story = {
  name: "Before the first update",
  args: { state: "first" },
};

export const FirstPhone: Story = {
  name: "Before the first update on a phone",
  args: { state: "first", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BeforePlan: Story = {
  name: "Before the first plan",
  args: { state: "before-plan" },
};

export const BeforePlanPhone: Story = {
  name: "Before the first plan on a phone",
  args: { state: "before-plan", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Unassigned: Story = {
  name: "No one pursues it",
  args: { state: "unassigned" },
};

export const UnassignedPhone: Story = {
  name: "No one pursues it on a phone",
  args: { state: "unassigned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Paused: Story = {
  name: "Live view paused",
  args: { state: "paused" },
};

export const PausedPhone: Story = {
  name: "Live view paused on a phone",
  args: { state: "paused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Revised: Story = {
  name: "Plan revision",
  args: { state: "revised" },
};

export const RevisedPhone: Story = {
  name: "Plan revision on a phone",
  args: { state: "revised", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OutOfPlan: Story = {
  name: "Not in the plan",
  args: { state: "out-of-plan" },
};

export const OutOfPlanPhone: Story = {
  name: "Not in the plan on a phone",
  args: { state: "out-of-plan", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Proposed: Story = {
  name: "Proposed work",
  args: { state: "proposed" },
};

export const ProposedPhone: Story = {
  name: "Proposed work on a phone",
  args: { state: "proposed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Viewer: Story = { name: "Viewer", args: { state: "viewer" } };

export const ViewerPhone: Story = {
  name: "Viewer on a phone",
  args: { state: "viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const History: Story = { name: "History", args: { state: "history" } };

export const HistoryPhone: Story = {
  name: "History on a phone",
  args: { state: "history", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotFound: Story = {
  name: "Address unknown",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Address unknown on a phone",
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

export const Offline: Story = { name: "Offline", args: { state: "offline" } };

export const OfflinePhone: Story = {
  name: "Offline on a phone",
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

export const Moved: Story = { name: "Moved", args: { state: "moved" } };

export const MovedPhone: Story = {
  name: "Moved on a phone",
  args: { state: "moved", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Archived: Story = {
  name: "Archived",
  args: { state: "archived" },
};

export const ArchivedPhone: Story = {
  name: "Archived on a phone",
  args: { state: "archived", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Removed: Story = { name: "Removed", args: { state: "removed" } };

export const RemovedPhone: Story = {
  name: "Removed on a phone",
  args: { state: "removed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OldVersion: Story = {
  name: "Version unavailable",
  args: { state: "old-version" },
};

export const OldVersionPhone: Story = {
  name: "Version unavailable on a phone",
  args: { state: "old-version", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const KeptVersion: Story = {
  name: "Older version kept",
  args: { state: "kept-version" },
};

export const KeptVersionPhone: Story = {
  name: "Older version kept on a phone",
  args: { state: "kept-version", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CanvasFit: Story = {
  name: "Canvas doesn’t fit",
  args: { state: "canvas-fit" },
};

export const CanvasFitPhone: Story = {
  name: "Canvas doesn’t fit on a phone",
  args: { state: "canvas-fit", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Blocked: Story = {
  name: "Blocked goal",
  args: { state: "blocked" },
};

export const BlockedPhone: Story = {
  name: "Blocked goal on a phone",
  args: { state: "blocked", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ZeroChapters: Story = {
  name: "No finished chapters",
  args: { state: "zero-chapters" },
};

export const ZeroChaptersPhone: Story = {
  name: "No finished chapters on a phone",
  args: { state: "zero-chapters", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OneChapter: Story = {
  name: "1 finished chapter",
  args: { state: "one-chapter" },
};

export const OneChapterPhone: Story = {
  name: "1 finished chapter on a phone",
  args: { state: "one-chapter", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ThreeChapters: Story = {
  name: "3 finished chapters",
  args: { state: "three-chapters" },
};

export const ThreeChaptersPhone: Story = {
  name: "3 finished chapters on a phone",
  args: { state: "three-chapters", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TwelveChapters: Story = {
  name: "12 finished chapters",
  args: { state: "twelve-chapters" },
};

export const TwelveChaptersPhone: Story = {
  name: "12 finished chapters on a phone",
  args: { state: "twelve-chapters", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ThirtyNineChapters: Story = {
  name: "39 finished chapters",
  args: { state: "thirty-nine-chapters" },
};

export const ThirtyNineChaptersPhone: Story = {
  name: "39 finished chapters on a phone",
  args: { state: "thirty-nine-chapters", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoNext: Story = {
  name: "No planned steps",
  args: { state: "no-next" },
};

export const NoNextPhone: Story = {
  name: "No planned steps on a phone",
  args: { state: "no-next", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OneNext: Story = {
  name: "1 planned step",
  args: { state: "one-next" },
};

export const OneNextPhone: Story = {
  name: "1 planned step on a phone",
  args: { state: "one-next", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SevenNext: Story = {
  name: "7 next steps",
  args: { state: "seven-next" },
};

export const SevenNextPhone: Story = {
  name: "7 next steps on a phone",
  args: { state: "seven-next", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OneCheck: Story = {
  name: "1 check",
  args: { state: "one-check" },
};

export const OneCheckPhone: Story = {
  name: "1 check on a phone",
  args: { state: "one-check", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ThreeChecks: Story = {
  name: "3 checks",
  args: { state: "three-checks" },
};

export const ThreeChecksPhone: Story = {
  name: "3 checks on a phone",
  args: { state: "three-checks", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NineChecks: Story = {
  name: "9 checks",
  args: { state: "nine-checks" },
};

export const NineChecksPhone: Story = {
  name: "9 checks on a phone",
  args: { state: "nine-checks", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoRequests: Story = {
  name: "No requests",
  args: { state: "no-requests" },
};

export const NoRequestsPhone: Story = {
  name: "No requests on a phone",
  args: { state: "no-requests", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OneRequest: Story = {
  name: "1 request",
  args: { state: "one-request" },
};

export const OneRequestPhone: Story = {
  name: "1 request on a phone",
  args: { state: "one-request", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NineRequests: Story = {
  name: "9 requests",
  args: { state: "nine-requests" },
};

export const NineRequestsPhone: Story = {
  name: "9 requests on a phone",
  args: { state: "nine-requests", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FourAgents: Story = {
  name: "4 agents",
  args: { state: "four-agents" },
};

export const FourAgentsPhone: Story = {
  name: "4 agents on a phone",
  args: { state: "four-agents", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Worst: Story = { name: "Worst case", args: { state: "worst" } };

export const WorstPhone: Story = {
  name: "Worst case on a phone",
  args: { state: "worst", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PausedUpdate: Story = {
  name: "Incoming update while paused",
  args: { state: "paused-update" },
};

export const PausedUpdatePhone: Story = {
  name: "Incoming update while paused on a phone",
  args: { state: "paused-update", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Pins: Story = {
  name: "Pin a goal live view",
  args: { state: "after" },
};

export const PinsPhone: Story = {
  name: "Pin a goal live view on a phone",
  args: { state: "after", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Standing: Story = {
  name: "Standing goal live view",
  args: { state: "standing" },
};

export const StandingFourteen: Story = {
  name: "Standing goal with fourteen periods",
  args: { state: "standing-fourteen" },
};

export const StandingHistory: Story = {
  name: "Standing goal History",
  args: { state: "standing-history" },
};

export const StandingDropped: Story = {
  name: "Dropped standing goal",
  args: { state: "standing-dropped" },
};

export const StandingReopened: Story = {
  name: "Reopened standing goal",
  args: { state: "standing-reopened" },
};

export const StandingOutline: Story = {
  name: "Standing goal Outline",
  args: { state: "standing-outline" },
};

export const StandingPhone: Story = {
  name: "Standing goal Outline on a phone",
  args: { state: "standing-phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const StandingGrid: Story = {
  name: "Standing goal period grid",
  args: { state: "standing-grid" },
};

export const StandingGridPhone: Story = {
  name: "Standing goal period grid on a phone",
  args: { state: "standing-grid-phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const StandingCatchUp: Story = {
  name: "Standing goal catch-up after 13 days",
  args: { state: "standing-catch-up" },
};

export const StandingCatchUpMissing: Story = {
  name: "Standing goal catch-up with missing update open",
  args: { state: "standing-catch-up-missing" },
};

export const CurrentChapter: Story = {
  name: "Current chapter",
  args: { state: "after" },
};

const liveClipboard = trackClipboardRefusal();
const rootGoal = { namespace: world.org.slug, space: "crew", key: "G-1" };

export const GoalLiveLinkCopyRefused: Story = {
  name: "Goal live view link copy refused",
  args: { state: "after" },
  beforeEach: liveClipboard.beforeEach,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const expected = requiredFixture(
      basedRouteHref(sampleStoryWebBase(""), "goal_live", rootGoal),
      "Goal Live address",
    );
    await userEvent.click(await page.findByTestId("live-menu"));
    await userEvent.click(await page.findByTestId("live-copy-link"));
    await expect(
      (await page.findByTestId("live-link-manual")).querySelector("pre"),
    ).toHaveTextContent(expected);
    await expect(liveClipboard.writes).toEqual([expected]);
  },
};

export const ConfirmClaimedPass: Story = {
  name: "Confirm the current goal revision with its claimed pass",
  args: { state: "claimed-focused" },
  async play({ canvasElement, globals }) {
    const page = within(canvasElement.ownerDocument.body);
    const t = storyTranslator(globals);
    const confirm = await page.findByTestId("goal-confirm-achieved");
    await expect(confirm).toHaveAccessibleName(
      t("web.goalOutlines.request.confirmAchieved"),
    );
    await expect(confirm).toBeDisabled();
    await expect(
      page.getByText("Launch asset checklist · Harbor"),
    ).toBeVisible();
    const passes =
      canvasElement.querySelectorAll<HTMLElement>("[data-proof-check]");
    await expect(passes).toHaveLength(1);
    const pass = requiredFixture(passes[0], "claimed proof check");
    await expect(pass).toHaveAccessibleName(
      t("web.goalOutlines.request.passThisCheck"),
    );
    await userEvent.click(pass);
    await userEvent.click(confirm);
    await expect(
      await page.findByText("Achieved Nov 25", { exact: true }),
    ).toBeVisible();
  },
};

function RoutedGoalLive({
  sponsor = false,
  restrictGoal = false,
}: {
  sponsor?: boolean;
  restrictGoal?: boolean;
}) {
  const session = useSpaceStorySession();
  const href = routePath("goal_live", rootGoal);
  const viewer = sponsor
    ? requiredFixture(framePerson("miles"), "Miles Carter")
    : sharedFrame.viewer;
  const reader = sampleReader(viewer, undefined, "crew");
  const [destination, navigate] = useSpaceStoryNavigation(href);
  return (
    <SpaceStoryDestination
      href={destination ?? href}
      phone={false}
      signedIn={reader}
      restrictedTo={restrictGoal ? ["space", "goal_live"] : undefined}
      session={session}
      navigate={navigate}
      onBack={() => {
        navigate(href);
      }}
    />
  );
}

export const GoalLiveStopCopyRefused: Story = {
  name: "Goal live view stop prompt copy refused",
  render: () => <RoutedGoalLive sponsor />,
  beforeEach: liveClipboard.beforeEach,
  async play({ canvasElement, globals }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByTestId("live-menu"));
    await userEvent.click(await page.findByTestId("live-extra-action"));
    await userEvent.click(await page.findByTestId("goal-copy-stop"));
    const selection = canvasElement.ownerDocument.getSelection()?.toString();
    await expect(selection).toBe(
      storyTranslator(globals)("web.goalOutlines.panel.stopPrompt", {
        goal: "\u2068Crew launch\u2069",
      }),
    );
    await expect(liveClipboard.writes).toEqual([selection]);
  },
};

export const GoalLiveWithoutGoalLinkCopyRefused: Story = {
  name: "Goal live view with the goal route withheld copy refused",
  render: () => <RoutedGoalLive restrictGoal />,
  beforeEach: liveClipboard.beforeEach,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByTestId("live-copy-link"));
    const fallback = (
      await page.findByTestId("live-link-manual")
    ).querySelector("pre");
    if (!fallback) throw new Error("Missing manual link text");
    await expect(fallback).toHaveTextContent(routePath("goal_live", rootGoal));
    await expect(liveClipboard.writes).toEqual([fallback.textContent]);
  },
};

export const UndoSendDateAnswer: Story = {
  name: "Undo a held send-date answer",
  args: { state: "question" },
  async play({ canvasElement, globals }) {
    const page = within(canvasElement.ownerDocument.body);
    const option = () =>
      waitFor(() =>
        requiredFixture(
          canvasElement.ownerDocument.querySelector<HTMLElement>(
            '[data-answer-option="2"]',
          ),
          "send-date option",
        ),
      );
    const dec12 = await option();
    await expect(dec12).toHaveTextContent("Dec 12");
    await userEvent.click(dec12);
    const undo = await page.findByTestId("goal-answer-undo");
    await expect(undo).toHaveAccessibleName(
      storyTranslator(globals)("web.outlines.task.undo"),
    );
    await userEvent.click(undo);
    await expect(await option()).toBeVisible();
  },
};

export const StaleLiveSelectionPhone: Story = {
  name: "Goal live view recovers from an unavailable selection on a phone",
  args: { state: "after", phone: true, addressedRecord: "removed-record" },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement, globals }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(page.queryByRole("dialog")).not.toBeInTheDocument();
    const review = await waitFor(() =>
      requiredFixture(
        canvasElement.querySelector<HTMLElement>("[data-live-request-action]"),
        "request action",
      ),
    );
    await expect(review).toHaveAccessibleName(
      storyTranslator(globals)("web.outlines.bar.review"),
    );
    await userEvent.click(review);
    const panel = await page.findByRole("dialog");
    await expect(panel).toHaveTextContent("Tidewater Print");
  },
};

export const ViewerCannotDecide: Story = {
  name: "A Goal Live viewer cannot answer the current request",
  args: { state: "viewer", addressedRequest: "question" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("heading", { name: "Crew launch" }),
    ).toBeVisible();
    await expect(
      page.queryByRole("button", { name: /Dec 12/u }),
    ).not.toBeInTheDocument();
    await expect(
      page.queryByTestId("goal-confirm-achieved"),
    ).not.toBeInTheDocument();
  },
};

export const DifferentFocusRequestRefused: Story = {
  name: "Goal Live rejects a different focused request ID",
  args: {
    state: "claimed-focused",
    focusedRequestId: "R-32",
    addressedRecord: "removed-record",
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("heading", { name: "Crew launch" }),
    ).toBeVisible();
    await expect(
      page.queryByTestId("goal-confirm-achieved"),
    ).not.toBeInTheDocument();
    await expect(
      canvasElement.querySelector("[data-proof-check]"),
    ).not.toBeInTheDocument();
  },
};

function GoalLiveVisit() {
  const [present, setPresent] = useState(true);
  return (
    <>
      <Button
        onClick={() => {
          setPresent((open) => !open);
        }}
      >
        {present ? "Leave live view" : "Return to live view"}
      </Button>
      {present && <GoalLiveStory state="question" />}
    </>
  );
}

export const DepartDuringSendDateHold: Story = {
  name: "Leave the live view during a held answer",
  render: () => <GoalLiveVisit />,
};
