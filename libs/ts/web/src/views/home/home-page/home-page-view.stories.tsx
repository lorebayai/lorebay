import { routePath } from "../../../routes";
import { FrameWebBase } from "../../../shell/app-frame";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import { useCallback, useRef, useState, type ComponentProps } from "react";
import { flushSync } from "react-dom";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { world } from "@lorebay/ui/story-data";
import { sampleNavigation, sharedFrame } from "../../../sample/frame";
import { contributors, sampleHomeData } from "../../../sample/home";
import { requiredFixture } from "../../../sample/required-fixture";
import { refuseClipboard } from "../../../sample/story-clipboard";
import { SpaceOverviewStory } from "../../../sample/space-overview-story";
import {
  SpaceStorySession,
  useSpaceStorySession,
} from "../../../sample/story-session";
import {
  SpaceStoryDestination,
  writeSpaceAnswer,
} from "../../../sample/space-story-route";
import { sampleReader } from "../../../sample/story-account";
import { widget } from "./catalog";
import { HomePageView } from "./home-page-view";
import type { HomeActionScope, HomeLayout, HomeQueue } from "./model";
import { states } from "../../../sample/home";
import { HomeStory } from "../../../sample/home-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Catch-up/Catch up/Home/Home page",
  component: HomeStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof HomeStory>;
export default meta;

type Story = StoryObj<typeof meta>;
type State = keyof typeof states;

function story(state: State, phone = false, name?: string): Story {
  return {
    name: name ?? (phone ? `${states[state]} · phone` : states[state]),
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Balanced: Story = {
  ...story("default"),
  name: "Balanced",
  tags: ["rtl"],
};
export const BalancedPhone: Story = {
  ...story("default", true),
  name: "Balanced on a phone",
  tags: ["rtl"],
};
export const Empty: Story = { ...story("empty"), name: "Nothing waits" };
export const EmptyPhone: Story = {
  ...story("empty", true),
  name: "Nothing waits on a phone",
};
export const FirstVisit: Story = {
  ...story("first", false, "Home, a first visit"),
  name: "Home, a first visit",
  args: {
    state: "first",
    hostWidget: {
      "host-widget": <SlotPlaceholder name="hostWidget" layout="block" />,
    },
  },
};
export const FirstVisitPhone: Story = {
  ...story("first", true),
  name: "First visit on a phone",
};
export const FirstSetup: Story = {
  ...story("first-setup"),
  name: "First visit · Get started",
};
export const FirstSetupPhone: Story = {
  ...story("first-setup", true),
  name: "First visit · Get started on a phone",
};
export const Viewer: Story = {
  ...story("viewer"),
  name: "Viewer · Follow along",
};
export const ViewerPhone: Story = {
  ...story("viewer", true),
  name: "Viewer · Follow along on a phone",
};
export const ViewerFirstVisit: Story = {
  ...story("viewer-first", false, "Home, a Viewer's first visit"),
  name: "Home, a Viewer's first visit",
};
export const ViewerFirstVisitPhone: Story = {
  ...story("viewer-first", true),
  name: "Viewer’s first visit on a phone",
};
export const LeadGoals: Story = {
  ...story("lead", false, "Home, the Lead goals template"),
  name: "Home, the Lead goals template",
};
export const LeadGoalsPhone: Story = {
  ...story("lead", true),
  name: "Lead goals on a phone",
};
export const Decide: Story = { ...story("decide"), name: "Decide" };
export const DecidePhone: Story = {
  ...story("decide", true),
  name: "Decide on a phone",
};
export const RunAgents: Story = { ...story("run"), name: "Run agents" };
export const RunAgentsPhone: Story = {
  ...story("run", true),
  name: "Run agents on a phone",
};
export const FollowAlong: Story = { ...story("follow"), name: "Follow along" };
export const FollowAlongPhone: Story = {
  ...story("follow", true),
  name: "Follow along on a phone",
};
export const Editing: Story = {
  ...story("edit", false, "Home, editing the layout"),
  name: "Home, editing the layout",
};
export const EditingPhone: Story = {
  ...story("edit", true),
  name: "Editing on a phone",
};

export const EditMovedPhone: Story = {
  ...story("edit", true),
  name: "Editing · a widget moved on a phone",
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog", {
      name: "Editing your Home",
    });
    await userEvent.click(
      await within(dialog).findByRole("button", {
        name: "Move Waiting on you down",
      }),
    );
    const list = within(dialog).getByRole("list", { name: "Widgets" });
    await expect(within(list).getAllByRole("listitem")[1]).toHaveTextContent(
      "Waiting on you",
    );
  },
};
export const EditChanged: Story = {
  ...story("edit-changed"),
  name: "Editing · Changed on another device",
};
export const EditRefused: Story = {
  ...story("edit-refused"),
  name: "Editing · The next save fails",
};
export const Limited: Story = {
  ...story("limited"),
  name: "Widgets limited to spaces",
};
export const LimitedPhone: Story = {
  ...story("limited", true),
  name: "Widgets limited to spaces · phone",
};
export const PageFailed: Story = {
  ...story("page-failed"),
  name: "Home failed to load",
};
export const PageFailedPhone: Story = {
  ...story("page-failed", true),
  name: "Home failed to load · phone",
};
export const CantShow: Story = {
  ...story("cant-show"),
  name: "A widget that can’t be shown",
};
export const CantShowPhone: Story = {
  ...story("cant-show", true),
  name: "A widget that can’t be shown · phone",
};
export const AskLongName: Story = {
  ...story("ask-long-name"),
  name: "No space yet · Ask an owner with a long name",
};
export const AskLongNamePhone: Story = {
  ...story("ask-long-name", true),
  name: "No space yet · Ask an owner with a long name · phone",
};
export const Invited: Story = {
  ...story("invited"),
  name: "Invitation waiting",
};
export const InvitedPhone: Story = {
  ...story("invited", true),
  name: "Invitation waiting on a phone",
};
export const InvitedPersonal: Story = {
  ...story("invited-personal"),
  name: "No space yet · Invitation waiting",
};
export const InvitedPersonalPhone: Story = {
  ...story("invited-personal", true),
  name: "No space yet · Invitation waiting on a phone",
};
export const InvitedConnected: Story = {
  ...story("invited-connected"),
  name: "No space yet · Codex connected, invitation waiting",
};
export const InvitedConnectedPhone: Story = {
  ...story("invited-connected", true),
  name: "No space yet · Codex connected, invitation waiting on a phone",
};
export const Templates: Story = { ...story("templates"), name: "Templates" };
export const TemplatesPhone: Story = {
  ...story("templates", true),
  name: "Templates on a phone",
};
export const Gallery: Story = {
  ...story("gallery"),
  name: "Gallery",
  args: {
    state: "gallery",
    homeUpkeep: <SlotPlaceholder name="homeUpkeep" layout="block" />,
  },
};
export const GalleryPhone: Story = {
  ...story("gallery", true),
  name: "Gallery on a phone",
};
export const Resize: Story = { ...story("resize"), name: "Resize and filter" };
export const ResizePhone: Story = {
  ...story("resize", true),
  name: "Resize and filter on a phone",
};
export const Limit: Story = { ...story("limit"), name: "50 widgets" };
export const LimitPhone: Story = {
  ...story("limit", true),
  name: "50 widgets on a phone",
};
export const Failed: Story = { ...story("failed"), name: "Widget failed" };
export const FailedPhone: Story = {
  ...story("failed", true),
  name: "Widget failed on a phone",
};
export const Slow: Story = { ...story("slow"), name: "Slow widget" };
export const SlowPhone: Story = {
  ...story("slow", true),
  name: "Slow widget on a phone",
};
export const Stale: Story = { ...story("stale"), name: "Stale widget" };
export const StalePhone: Story = {
  ...story("stale", true),
  name: "Stale widget on a phone",
};
export const WaitingFailed: Story = {
  ...story("waiting-failed"),
  name: "Waiting on you · Failed",
};
export const WaitingFailedPhone: Story = {
  ...story("waiting-failed", true),
  name: "Waiting on you · Failed on a phone",
};
export const WaitingStale: Story = {
  ...story("waiting-stale"),
  name: "Waiting on you · Stale",
};
export const WaitingStalePhone: Story = {
  ...story("waiting-stale", true),
  name: "Waiting on you · Stale on a phone",
};
export const GoalsFailed: Story = {
  ...story("goals-failed"),
  name: "My goals · Failed",
};
export const GoalsFailedPhone: Story = {
  ...story("goals-failed", true),
  name: "My goals · Failed on a phone",
};
export const GoalsStale: Story = {
  ...story("goals-stale"),
  name: "My goals · Stale",
};
export const GoalsStalePhone: Story = {
  ...story("goals-stale", true),
  name: "My goals · Stale on a phone",
};
export const SentenceRisk: Story = {
  ...story("sentence-risk"),
  name: "Sentence · At risk",
};
export const SentenceRiskPhone: Story = {
  ...story("sentence-risk", true),
  name: "Sentence · At risk on a phone",
};
export const SentenceClear: Story = {
  ...story("sentence-clear"),
  name: "Sentence · On track",
};
export const SentenceClearPhone: Story = {
  ...story("sentence-clear", true),
  name: "Sentence · On track on a phone",
};
export const SentenceMany: Story = {
  ...story("sentence-many"),
  name: "Sentence · Two off track",
};
export const SentenceManyPhone: Story = {
  ...story("sentence-many", true),
  name: "Sentence · Two off track on a phone",
};
export const SentenceRtl: Story = {
  tags: ["rtl"],
  ...story("sentence-rtl"),
  name: "Sentence · Long Arabic goal",
};
export const SentenceRtlPhone: Story = {
  tags: ["rtl"],
  ...story("sentence-rtl", true),
  name: "Sentence · Long Arabic goal on a phone",
};
export const AnsweredFirst: Story = {
  ...story("answered-first"),
  name: "Question · Answered elsewhere",
};
export const AnsweredFirstPhone: Story = {
  ...story("answered-first", true),
  name: "Question · Answered elsewhere on a phone",
};
export const AnswerReceipts: Story = {
  ...story("answer-receipts"),
  name: "Question · Answered, picked up and addressed",
};
export const AnswerReceiptsPhone: Story = {
  ...story("answer-receipts", true),
  name: "Question · Answered, picked up and addressed on a phone",
};
export const UnknownAddress: Story = {
  ...story("unknown-address"),
  name: "Address · Unknown",
};
export const UnknownAddressPhone: Story = {
  ...story("unknown-address", true),
  name: "Address · Unknown on a phone",
};
export const ForbiddenAddress: Story = {
  ...story("forbidden-address"),
  name: "Address · No access",
};
export const ForbiddenAddressPhone: Story = {
  ...story("forbidden-address", true),
  name: "Address · No access on a phone",
};
export const CantOpen: Story = { ...story("cant-open"), name: "Can’t open" };
export const CantOpenPhone: Story = {
  ...story("cant-open", true),
  name: "Can’t open on a phone",
};
export const LeftSpace: Story = {
  ...story("left-space"),
  name: "Left a space",
};
export const LeftSpacePhone: Story = {
  ...story("left-space", true),
  name: "Left a space on a phone",
};
export const NoSpace: Story = {
  ...story("no-space"),
  name: "No space yet · Browse",
};
export const NoSpacePhone: Story = {
  ...story("no-space", true),
  name: "No space yet · Browse on a phone",
};
export const AskOwner: Story = {
  ...story("ask-owner"),
  name: "No space yet · Ask an owner",
};
export const AskOwnerPhone: Story = {
  ...story("ask-owner", true),
  name: "No space yet · Ask an owner on a phone",
};
export const PersonalEmpty: Story = {
  ...story("personal-empty"),
  name: "Personal namespace · No space",
};
export const PersonalEmptyPhone: Story = {
  ...story("personal-empty", true),
  name: "Personal namespace · No space on a phone",
};
export const ConnectAi: Story = {
  ...story("connect-ai"),
  name: "No space yet · Connect your AI",
};
export const ConnectAiPhone: Story = {
  ...story("connect-ai", true),
  name: "No space yet · Connect your AI on a phone",
};
export const ConnectAiOrganization: Story = {
  ...story("connect-ai-org"),
  name: "No space yet · Connect your AI to an organization",
};
export const ConnectAiOrganizationPhone: Story = {
  ...story("connect-ai-org", true),
  name: "No space yet · Connect your AI to an organization on a phone",
};
export const ConnectAiWithSpace: Story = {
  ...story("connect-ai-space"),
  name: "Connect your AI with a space",
};
export const ConnectAiWithSpacePhone: Story = {
  ...story("connect-ai-space", true),
  name: "Connect your AI with a space on a phone",
};
export const Suggested: Story = {
  ...story("suggested"),
  name: "Suggested template",
};
export const SuggestedPhone: Story = {
  ...story("suggested", true),
  name: "Suggested template on a phone",
};
export const SuggestedWidget: Story = {
  ...story("suggested-widget"),
  name: "Suggested widget",
};
export const SuggestedWidgetPhone: Story = {
  ...story("suggested-widget", true),
  name: "Suggested widget on a phone",
};
export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Worst case on a phone",
};
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};
export const OfflinePopulated: Story = {
  ...story("offline-populated"),
  name: "Offline · Last view",
};
export const OfflinePopulatedPhone: Story = {
  ...story("offline-populated", true),
  name: "Offline · Last view on a phone",
};
export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};
export const RequestReview: Story = {
  ...story("request-review"),
  name: "Focused · result review",
};
export const RequestReviewPhone: Story = {
  ...story("request-review", true),
  name: "Focused · result review on a phone",
};
const homeReviewStorage = "home-story:request-review";

function isolateHomeReview() {
  const previous = sessionStorage.getItem(homeReviewStorage);
  sessionStorage.removeItem(homeReviewStorage);
  return () => {
    if (previous === null) sessionStorage.removeItem(homeReviewStorage);
    else sessionStorage.setItem(homeReviewStorage, previous);
  };
}

async function selectDeclineReason(
  body: HTMLElement,
  reason: "Not needed" | "Wrong approach" | "Duplicate of T-n",
  userClick: (element: Element) => Promise<void>,
) {
  const page = within(body);
  const review = within(
    await page.findByRole("dialog", { name: "Review result" }),
  );
  await expect(
    await review.findByRole("button", { name: "Accept version 2" }),
  ).toBeVisible();
  await userClick(review.getByRole("button", { name: "Decline…" }));
  await userClick(await review.findByRole("combobox", { name: "Reason" }));
  await userClick(await page.findByRole("option", { name: reason }));
  return review;
}

async function expectHomeReviewReceipt(
  body: HTMLElement,
  result: "accepted" | "declined",
  receipt: string,
) {
  const page = within(body);
  await expect(await page.findByText(receipt, { exact: true })).toBeVisible();
  await expect(
    page.queryByRole("dialog", { name: "Review result" }),
  ).not.toBeInTheDocument();
  await waitFor(async () => {
    const stored = new URLSearchParams(
      sessionStorage.getItem(homeReviewStorage) ?? "",
    );
    await expect(stored.getAll("resolved")).toEqual(["R-35"]);
    await expect(stored.get("result")).toBe(result);
    await expect(stored.get("receipt")).toBe(receipt);
  });
}

function declineCrewReview(
  reason: "Not needed" | "Wrong approach",
): NonNullable<Story["play"]> {
  return async ({ canvasElement, userEvent }) => {
    const body = canvasElement.ownerDocument.body;
    const review = await selectDeclineReason(body, reason, userEvent.click);
    await userEvent.click(
      review.getByRole("button", { name: "Decline result" }),
    );
    await expectHomeReviewReceipt(
      body,
      "declined",
      `Declined Crew FAQ and emails · version 2 · ${reason}`,
    );
  };
}

export const ResultReviewDeclinedNotNeeded: Story = {
  ...story("request-review"),
  name: "Decline the Crew result as not needed",
  beforeEach: isolateHomeReview,
  play: declineCrewReview("Not needed"),
};

export const ResultReviewDeclinedWrongApproach: Story = {
  ...story("request-review"),
  name: "Decline the Crew result for the wrong approach",
  beforeEach: isolateHomeReview,
  play: declineCrewReview("Wrong approach"),
};

export const ResultReviewDeclinedDuplicate: Story = {
  ...story("request-review"),
  name: "Decline the Crew result as a duplicate of another Crew task",
  beforeEach: isolateHomeReview,
  async play({ canvasElement, userEvent }) {
    const body = canvasElement.ownerDocument.body;
    const review = await selectDeclineReason(
      body,
      "Duplicate of T-n",
      userEvent.click,
    );
    await userEvent.type(
      await review.findByRole("textbox", { name: "Duplicate task key" }),
      "T-22",
    );
    await userEvent.click(
      review.getByRole("button", { name: "Decline result" }),
    );
    await expectHomeReviewReceipt(
      body,
      "declined",
      "Declined Crew FAQ and emails · version 2 · Duplicate of T-22",
    );
  },
};

export const ResultReviewDuplicateRefused: Story = {
  ...story("request-review"),
  name: "Home review refuses self and other-space duplicates",
  beforeEach: isolateHomeReview,
  async play({ canvasElement, userEvent }) {
    const review = await selectDeclineReason(
      canvasElement.ownerDocument.body,
      "Duplicate of T-n",
      userEvent.click,
    );
    const duplicate = await review.findByRole("textbox", {
      name: "Duplicate task key",
    });
    await userEvent.type(duplicate, "T-19");
    await expect(
      review.getByRole("button", { name: "Decline result" }),
    ).toBeDisabled();
    await userEvent.clear(duplicate);
    await userEvent.type(duplicate, "T-47");
    await userEvent.click(
      review.getByRole("button", { name: "Decline result" }),
    );
    const stored = new URLSearchParams(
      sessionStorage.getItem(homeReviewStorage) ?? "",
    );
    await expect(stored.getAll("resolved")).toEqual([]);
    await expect(stored.get("result")).toBeNull();
  },
};

export const ResultReviewAccepted: Story = {
  ...story("request-review"),
  name: "Accept the current Crew result from Home",
  beforeEach: isolateHomeReview,
  async play({ canvasElement, userEvent }) {
    const body = canvasElement.ownerDocument.body;
    const page = within(body);
    const review = within(
      await page.findByRole("dialog", { name: "Review result" }),
    );
    await userEvent.click(
      await review.findByRole("button", { name: "Accept version 2" }),
    );
    await expectHomeReviewReceipt(
      body,
      "accepted",
      "Accepted Crew FAQ and emails · version 2",
    );
  },
};

export const KnowledgeReview: Story = {
  ...story("knowledge-review"),
  name: "Focused · Knowledge review",
};
export const KnowledgeReviewPhone: Story = {
  ...story("knowledge-review", true),
  name: "Focused · Knowledge review on a phone",
};
export const KnowledgeBatches: Story = {
  ...story("knowledge-batches"),
  name: "Knowledge to review · Same-space batches",
};
export const KnowledgeBatchesPhone: Story = {
  ...story("knowledge-batches", true),
  name: "Knowledge to review · Same-space batches on a phone",
};
export const KnowledgeBatchesResolved: Story = {
  ...story("knowledge-batches-resolved"),
  name: "Knowledge to review · One batch resolved",
};
export const KnowledgeBatchesResolvedPhone: Story = {
  ...story("knowledge-batches-resolved", true),
  name: "Knowledge to review · One batch resolved on a phone",
};
export const AgentAnswer: Story = {
  ...story("agent-answer"),
  name: "My agents · answer",
};
export const AgentAnswerPhone: Story = {
  ...story("agent-answer", true),
  name: "My agents · answer on a phone",
};
export const Phone: Story = {
  ...story("default", true, "Phone, Home"),
  name: "Phone, Home",
};
export const ReadOnly: Story = {
  ...story("viewer", false, "Read only"),
  name: "Read only",
};
export const ReadOnlyPhone: Story = {
  ...story("viewer", true, "Read only · phone"),
  name: "Read only · phone",
};

export const GoalPrompt: Story = {
  ...story("goal-prompt"),
  name: "My goals · Copy a prompt",
};
export const GoalPromptPhone: Story = {
  ...story("goal-prompt", true),
  name: "My goals · Copy a prompt on a phone",
};

export const SinceYouLookedByGoal: Story = {
  ...story("changes-by-goal"),
  name: "Since you looked · By goal in a space",
};
export const SinceYouLookedByGoalPhone: Story = {
  ...story("changes-by-goal", true),
  name: "Since you looked · By goal in a space on a phone",
};

async function attemptHomePin({
  canvas,
  canvasElement,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  const page = within(canvasElement.ownerDocument.body);
  const goal = requiredFixture(
    canvas
      .getAllByRole("link")
      .find((link) => link.getAttribute("href")?.endsWith("/goals/G-1")),
    "Pinned Crew launch goal",
  );
  await userEvent.click(goal);
  await userEvent.click(
    await canvas.findByRole("button", {
      name: "Goal actions",
    }),
  );
  await userEvent.click(
    await page.findByRole("button", {
      name: "Pin to Home",
    }),
  );
  await waitFor(async () => {
    await expect(page.getByText(/Home holds up to 100 pins/)).toBeVisible();
  });
}

export const HomePinLimitPhone: Story = {
  ...story("default", true),
  name: "Home already has 100 pins on a phone",
  play: attemptHomePin,
  render: () => <SpaceOverviewStory state="home-pin-limit" phone />,
};

export const GoalPromptCopyRefused: Story = {
  ...story("goal-prompt", false, "Goal prompt copy refused"),
  beforeEach: refuseClipboard,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      requiredFixture(
        canvas.getAllByRole("button", { name: "Copy goal prompt" })[0],
        "Goal prompt control",
      ),
    );
    await expect(
      await canvas.findByLabelText("Goal prompt to copy by hand"),
    ).toHaveTextContent(/Crew/i);
  },
};

const homeData = sampleHomeData("lead");
const crewQuestion = requiredFixture(
  homeData.requests.find(({ id }) => id === "R-31"),
  "Crew launch question",
);
const crewAnswer = requiredFixture(
  crewQuestion.options?.find(({ recommended }) => recommended),
  "Recommended Crew launch answer",
);

function homeProps(): Pick<
  ComponentProps<typeof HomePageView>,
  | "navigation"
  | "namespaceId"
  | "firstName"
  | "attention"
  | "spaces"
  | "goals"
  | "currentGoals"
  | "agents"
  | "contributors"
  | "changes"
  | "widgets"
  | "frame"
> {
  return {
    navigation: sampleNavigation(sharedFrame, undefined, true),
    namespaceId: world.org.slug,
    firstName: world.me.name.split(" ")[0] ?? world.me.name,
    attention: "waiting",
    spaces: homeData.spaces,
    goals: homeData.goals,
    currentGoals: homeData.currentGoals,
    agents: homeData.agents,
    contributors,
    changes: homeData.changes,
    widgets: homeData.widgets,
    frame: {
      ...sharedFrame,
      onNavigate: () => undefined,
      onSignOut: () => undefined,
      singleKeyShortcuts: true,
    },
  };
}

function HomeUndoStory({ refuse = false }: { refuse?: boolean }) {
  const session = useSpaceStorySession([]);
  const [held, setHeld] = useState<{ id: string; text: string }>();
  const [phase, setPhase] = useState<"ready" | "stale">("ready");
  const [calls, setCalls] = useState<readonly string[]>([]);
  const [preStaleCount, setPreStaleCount] = useState<number>();
  const started = useRef(0);
  const undo = useCallback(
    (scope: HomeActionScope) => {
      started.current += 1;
      const undone = writeSpaceAnswer(
        session,
        crewQuestion,
        "default",
        undefined,
      );
      setCalls((current) => [
        ...current,
        `${scope.namespaceId} · ${crewQuestion.target.spaceId} · ${crewQuestion.id} · ${undone.kind}`,
      ]);
      if (undone.kind !== "undone") return false;
      setHeld(undefined);
      return true;
    },
    [session],
  );
  const queue: HomeQueue = {
    requests: [crewQuestion],
    pending: new Set(held ? [] : [crewQuestion.id]),
    receipts: held
      ? { [crewQuestion.id]: { ...held, onUndo: undo } }
      : undefined,
    onAnswer: (request, answer, held, optionId, scope) => {
      if (
        scope.namespaceId !== world.org.slug ||
        request.id !== crewQuestion.id ||
        request.target.spaceId !== crewQuestion.target.spaceId ||
        !held
      )
        return false;
      const result = writeSpaceAnswer(
        session,
        request,
        "default",
        undefined,
        { verb: "Answered", answer },
        {
          pickedOptionId: refuse ? "unavailable-option" : optionId,
        },
      );
      if (result.kind !== "held") return false;
      setHeld({
        id: `${crewQuestion.id}:${String(result.until)}`,
        text: `Answered ${result.outcome.answer}`,
      });
      return true;
    },
  };
  return (
    <div
      onClick={(event) => {
        if (
          !(event.target instanceof Element) ||
          event.target.closest("button")?.textContent.trim() !== "Undo"
        )
          return;
        flushSync(() => {
          setPreStaleCount(started.current);
          setPhase("stale");
        });
      }}
    >
      <HomePageView
        {...homeProps()}
        canAnswer
        canEdit
        layout={homeData.layout}
        queue={queue}
        state={phase}
      />
      <output aria-label="Home frame state">{phase}</output>
      <output aria-label="Undo calls before stale">{preStaleCount}</output>
      <output aria-label="Accepted Undo">{calls.join("\n")}</output>
    </div>
  );
}

export const AcceptedUndoSurvivesStale: Story = {
  ...story("lead", false, "Accepted Undo survives a stale Home"),
  render: () => <HomeUndoStory />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: new RegExp(crewAnswer.label, "i") }),
    );
    const undo = await canvas.findByRole("button", {
      name: "Undo",
    });
    await expect(undo).toBeEnabled();
    await userEvent.click(undo);
    await expect(canvas.getByLabelText("Home frame state")).toHaveTextContent(
      /^stale$/,
    );
    await expect(
      canvas.getByLabelText("Undo calls before stale"),
    ).toHaveTextContent(/^0$/);
    await expect(canvas.getByLabelText("Accepted Undo")).toHaveTextContent(
      /^rowanfield · crew · R-31 · undone$/,
    );
  },
};

export const RefusedHomeAnswer: Story = {
  ...story("lead", false, "Home keeps a refused answer open"),
  render: () => <HomeUndoStory refuse />,
  play: async ({ canvas, userEvent }) => {
    const answer = canvas.getByRole("button", {
      name: new RegExp(crewAnswer.label, "i"),
    });
    await userEvent.click(answer);
    await expect(answer).toBeEnabled();
    await expect(
      canvas.queryByRole("button", { name: "Undo" }),
    ).not.toBeInTheDocument();
  },
};

const recordLayoutWrite =
  fn<(layout: HomeLayout, scope: HomeActionScope) => void>();

function ThrowingHomeEdit() {
  const session = useSpaceStorySession([]);
  const [draft, setDraft] = useState<HomeLayout>(homeData.layout);
  const [editing, setEditing] = useState(true);
  const [phase, setPhase] = useState<"ready" | "stale">("ready");
  const [callsBeforeStale, setCallsBeforeStale] = useState<number>();
  const attempt = useRef(0);

  return (
    <div
      onClick={(event) => {
        if (
          attempt.current ||
          !(event.target instanceof Element) ||
          event.target.closest("button")?.textContent.trim() !== "Save"
        )
          return;
        flushSync(() => {
          setCallsBeforeStale(attempt.current);
          setPhase("stale");
        });
      }}
    >
      <HomePageView
        {...homeProps()}
        canEdit
        state={phase}
        onRefresh={() => {
          setPhase("ready");
        }}
        layout={session.homeLayout ?? homeData.layout}
        queue={{ requests: [] }}
        edit={
          editing
            ? {
                layout: draft,
                panel: null,
                onItemsChange: (items) => {
                  setDraft((current) => ({ ...current, items }));
                  return true;
                },
                onSave: (layout, scope) => {
                  attempt.current += 1;
                  recordLayoutWrite(layout, scope);
                  if (attempt.current === 1)
                    throw new Error("Layout save failed");
                  session.setHomeLayout(layout);
                  setEditing(false);
                },
                onCancel: () => {
                  setEditing(false);
                },
                onReset: setDraft,
                onPanelChange: () => undefined,
                onAdd: () => false,
              }
            : undefined
        }
      />
      <output aria-label="Save frame state">{phase}</output>
      <output aria-label="Save calls before stale">{callsBeforeStale}</output>
    </div>
  );
}

export const ThrowingEditRetry: Story = {
  ...story("edit", false, "Retry a Home edit after its callback throws"),
  name: "Retry a Home edit after its callback throws",
  render: () => <ThrowingHomeEdit />,
  beforeEach: () => {
    recordLayoutWrite.mockClear();
  },
  play: async ({ canvas, userEvent }) => {
    const expected: HomeLayout = {
      ...homeData.layout,
      items: homeData.layout.items.filter(({ kind }) => kind !== "goals"),
      pinIds: homeData.widgets.pinned.pins
        .filter(({ kind }) => kind !== "file" && kind !== "link")
        .map(({ id }) => id),
    };
    const scope = { namespaceId: world.org.slug, namespace: world.org.slug };
    await userEvent.click(
      canvas.getByRole("button", { name: "Remove My goals" }),
    );
    const save = canvas.getByRole("button", { name: "Save" });
    await expect(save).toBeEnabled();
    await userEvent.click(save);
    await expect(
      canvas.getByLabelText("Save calls before stale"),
    ).toHaveTextContent(/^0$/);
    await expect(canvas.getByLabelText("Save frame state")).toHaveTextContent(
      /^stale$/,
    );
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "Couldn’t save this change. Try again.",
    );
    await expect(recordLayoutWrite).toHaveBeenCalledTimes(1);
    await expect(recordLayoutWrite).toHaveBeenNthCalledWith(1, expected, scope);
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await expect(canvas.getByLabelText("Save frame state")).toHaveTextContent(
      /^ready$/,
    );
    await expect(recordLayoutWrite).toHaveBeenCalledTimes(1);
    await userEvent.click(canvas.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(recordLayoutWrite).toHaveBeenCalledTimes(2));
    await expect(recordLayoutWrite).toHaveBeenNthCalledWith(2, expected, scope);
    await expect(
      canvas.queryByRole("button", { name: "Save" }),
    ).not.toBeInTheDocument();
  },
};

export const StorageByGoal: Story = {
  ...story("lead", false, "Storage split by goal"),
  render: () => (
    <HomePageView
      {...homeProps()}
      canSeeStorage
      layout={{
        ...homeData.layout,
        items: [
          {
            ...widget("storage", "L"),
            subjectSpaceId: "crew",
            scope: ["crew"],
          },
        ],
      }}
      queue={{ requests: [] }}
    />
  ),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "Storage options" }),
    );
    await userEvent.click(
      await page.findByRole("menuitemradio", { name: "Split by goal" }),
    );
    const goal = requiredFixture(
      homeData.goals.find(({ key }) => key === "G-1"),
      "Crew launch goal",
    );
    const rows = canvas.getAllByRole("listitem");
    await expect(rows).toHaveLength(4);
    await expect(rows[0]).toHaveTextContent(`${goal.name}26 GB`);
    await expect(rows[1]).toHaveTextContent("Crew launch webinar16 GB");
    await expect(rows[2]).toHaveTextContent("Files outside a goal11 GB");
    await expect(rows[3]).toHaveTextContent("Other spaces147 GB");
  },
};

const overlappingReviewBase = "/rowanfield/crew/files";
export const HomeReviewOpensMountedGoal: Story = {
  ...RequestReview,
  name: "Open the Goal from a mounted Home result review",
  beforeEach: isolateHomeReview,
  decorators: [
    (View) => (
      <FrameWebBase.Provider value={overlappingReviewBase}>
        <View />
      </FrameWebBase.Provider>
    ),
  ],
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const review = within(
      await page.findByRole("dialog", { name: "Review result" }),
    );
    const goal = await review.findByRole("link", { name: "Crew launch" });
    await expect(goal).toHaveAttribute(
      "href",
      overlappingReviewBase +
        routePath("goal", {
          namespace: world.org.slug,
          space: "crew",
          key: "G-1",
        }),
    );
    await userEvent.click(goal);
    await expect(
      await page.findByRole("heading", { name: "Crew launch" }),
    ).toBeVisible();
    await expect(
      page.queryByRole("dialog", { name: "Review result" }),
    ).not.toBeInTheDocument();
  },
};

const crewFilesAddress = routePath("files", {
  namespace: world.org.slug,
  space: "crew",
});
const homeAddress = routePath("home");

function HomeResultFilesSession() {
  const session = useSpaceStorySession();
  const data = sampleHomeData("default");
  const [href, setHref] = useState(homeAddress);
  return (
    <SpaceStorySession.Provider value={session}>
      {href === homeAddress ? (
        <HomeStory
          state="default"
          linked={{
            frame: { ...sharedFrame, spaces: data.spaces },
            writable: !data.viewer,
            viewer: data.viewer,
            queue: { requests: data.requests },
            changes: data.changes,
            widgets: data.widgets,
            spaceWidgets: {},
            onLayoutChange: session.setHomeLayout,
            onNavigate: setHref,
          }}
        />
      ) : (
        <SpaceStoryDestination
          href={href}
          session={session}
          signedIn={sampleReader(sharedFrame.viewer)}
          phone={false}
          navigate={setHref}
          onBack={() => {
            setHref(homeAddress);
          }}
        />
      )}
      <output aria-label="Opened Home destination">{href}</output>
    </SpaceStorySession.Provider>
  );
}

export const HomeCrewResultFiles: Story = {
  ...Balanced,
  name: "Home opens All files for the Crew FAQ task",
  render: () => <HomeResultFilesSession />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Crew FAQ and emails/u }),
    );
    await expect(
      await page.findByRole("heading", { name: "All files" }),
    ).toBeVisible();
    await expect(
      page.getByLabelText("Opened Home destination").textContent,
    ).toBe(crewFilesAddress + "?view=all&task=T-19");
    await expect(page.getByText("Crew FAQ", { exact: true })).toBeVisible();
    await expect(
      page.queryByText("Launch deck", { exact: true }),
    ).not.toBeInTheDocument();
  },
};
