import { routePath } from "../../../routes";
import { FrameWebBase } from "../../../shell/app-frame";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import { useRef, useState, type ComponentProps } from "react";
import { flushSync } from "react-dom";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { shownStorage, TrimOlderVersionsDialog } from "@lorebay/ui/storage";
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
  name: "First visit · First steps",
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole("button", { name: "Codex" })).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Home menu" }),
    ).toBeVisible();
  },
};
export const FirstSetupPhone: Story = {
  ...story("first-setup", true),
  name: "First visit · First steps on a phone",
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
      name: "Edit layout",
    });
    await expect(
      within(dialog).queryByRole("button", {
        name: "Reorder \u2068Waiting on you\u2069",
      }),
    ).not.toBeInTheDocument();
    const grip = await within(dialog).findByRole("button", {
      name: "Reorder \u2068My goals\u2069",
    });
    // The sheet moves focus in after it opens and would take it off the grip.
    await waitFor(() =>
      expect(dialog.contains(dialog.ownerDocument.activeElement)).toBe(true),
    );
    grip.focus();
    await userEvent.keyboard(" {ArrowDown} ");
    const switches = within(dialog).getAllByRole("switch");
    await expect(switches[0]).toHaveAccessibleName("Waiting on you");
    await expect(switches[2]).toHaveAccessibleName("My goals");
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
  reason: "Not needed" | "Duplicate of T-n",
  userClick: (element: Element) => Promise<void>,
) {
  const page = within(body);
  const review = within(
    await page.findByRole("dialog", { name: "Review result" }),
  );
  await userClick(review.getByRole("button", { name: "Decline" }));
  await userClick(await review.findByRole("combobox", { name: "Reason" }));
  await userClick(await page.findByRole("option", { name: reason }));
  return review;
}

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
      review.getByRole("button", { name: "Decline" }),
    ).toBeDisabled();
    await userEvent.clear(duplicate);
    await userEvent.type(duplicate, "T-47");
    await userEvent.click(review.getByRole("button", { name: "Decline" }));
    const stored = new URLSearchParams(
      sessionStorage.getItem(homeReviewStorage) ?? "",
    );
    await expect(stored.getAll("resolved")).toEqual([]);
    await expect(stored.get("result")).toBeNull();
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
  const existingGoal = canvas
    .queryAllByRole("link")
    .find((link) => link.getAttribute("href")?.endsWith("/goals/G-1"));
  if (existingGoal) {
    await userEvent.click(existingGoal);
  } else {
    const goalsRow = requiredFixture(
      canvasElement.querySelector<HTMLElement>('[data-layout-kind="goals"]'),
      "Phone Goals summary row",
    );
    await userEvent.click(goalsRow);
    const panel = await page.findByRole("complementary", { name: "Goals" });
    const goalButton = await waitFor(() =>
      requiredFixture(
        panel.querySelector<HTMLElement>('[data-goal-key="G-1"] button'),
        "Pinned Crew launch goal",
      ),
    );
    await userEvent.click(goalButton);
    await userEvent.click(await page.findByRole("link", { name: "View goal" }));
  }
  await userEvent.click(
    await page.findByRole("button", {
      name: "Goal actions",
    }),
  );
  await userEvent.click(
    await page.findByRole("button", {
      name: "Pin to Home",
    }),
  );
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

function HomeAnswerStory({
  refuse = false,
  phone = false,
  initiallyHeld = false,
}: {
  refuse?: boolean;
  phone?: boolean;
  initiallyHeld?: boolean;
}) {
  const session = useSpaceStorySession([]);
  const [hold, setHold] = useState<
    | { id: string; state: "held"; optionId: string; optionLabel: string }
    | undefined
  >(
    initiallyHeld
      ? {
          id: "01940000-0000-7000-8000-000000000001",
          state: "held",
          optionId: crewAnswer.id,
          optionLabel: crewAnswer.label,
        }
      : undefined,
  );
  const failedAgents = [
    ...homeData.agents,
    {
      id: "agent-failed-pip",
      name: "Pip",
      space: "crew",
      harness: "claude",
      tint: 2 as const,
      spaces: ["crew"],
      state: "Failed" as const,
      task: {
        title: "Sync launch sheet",
        update: "API rate limit reached",
        step: 2,
        total: 5,
      },
    },
  ];
  const queue: HomeQueue = {
    requests: [{ ...crewQuestion, answerVersion: 1, hold }],
    total: 3,
    onAnswer: (request, answer, _held, optionId, scope) => {
      if (
        scope.namespaceId !== world.org.slug ||
        request.id !== crewQuestion.id ||
        request.target.spaceId !== crewQuestion.target.spaceId ||
        refuse ||
        !optionId
      )
        return false;
      const result = writeSpaceAnswer(
        session,
        request,
        "default",
        undefined,
        { verb: "Answered", answer },
        { pickedOptionId: optionId },
      );
      if (result.kind !== "held") return false;
      setHold({
        id: "01940000-0000-7000-8000-000000000002",
        state: "held",
        optionId,
        optionLabel: result.outcome.answer,
      });
      return true;
    },
  };
  return (
    <HomePageView
      {...homeProps()}
      phone={phone}
      agents={failedAgents}
      canAnswer
      canEdit
      layout={homeData.layout}
      queue={queue}
    />
  );
}

export const AnswerableWithFailed: Story = {
  ...story("default", false, "Home answerable question with failed agent"),
  render: () => <HomeAnswerStory />,
};

export const AnswerableWithFailedPhone: Story = {
  ...story(
    "default",
    true,
    "Home answerable question with failed agent on phone",
  ),
  render: () => <HomeAnswerStory phone />,
};

export const EmptyWithFailedPhone: Story = {
  ...story("empty", true, "Home nothing waiting with failed task on phone"),
  render: () => (
    <HomePageView
      {...homeProps()}
      phone
      agents={[
        ...homeData.agents,
        {
          id: "agent-failed-pip",
          name: "Pip",
          space: "crew",
          harness: "claude",
          tint: 2 as const,
          state: "Failed" as const,
          task: {
            title: "Sync launch sheet",
            update: "API rate limit reached",
            step: 2,
            total: 5,
          },
        },
      ]}
      canAnswer
      canEdit
      layout={homeData.layout}
      queue={{ requests: [], total: 0 }}
    />
  ),
};

export const AnsweredHomeCard: Story = {
  ...story("default", false, "Home card after an answer"),
  render: () => <HomeAnswerStory initiallyHeld />,
};

export const AcceptedUndoSurvivesStale: Story = {
  ...story("lead", false, "Home answers and links to Undo in Inbox"),
  render: () => <HomeAnswerStory />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: new RegExp(crewAnswer.label, "i") }),
    );
    const undo = await canvas.findByRole("link", {
      name: "Undo in the Inbox",
    });
    await expect(undo).toHaveAttribute(
      "href",
      expect.stringContaining("request=R-31"),
    );
  },
};

export const RefusedHomeAnswer: Story = {
  ...story("lead", false, "Home keeps a refused answer open"),
  render: () => <HomeAnswerStory refuse />,
  play: async ({ canvas, userEvent }) => {
    const answer = canvas.getByRole("button", {
      name: new RegExp(crewAnswer.label, "i"),
    });
    await userEvent.click(answer);
    await expect(answer).toBeEnabled();
    await expect(await canvas.findByRole("alert")).toBeVisible();
    await expect(
      canvas.queryByRole("link", { name: "Undo in the Inbox" }),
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
  const [saveAttempts, setSaveAttempts] = useState(0);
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
                saveError:
                  saveAttempts === 1
                    ? "Couldn’t save this change. Try again."
                    : undefined,
                onRetrySave:
                  saveAttempts === 1
                    ? () => {
                        attempt.current += 1;
                        setSaveAttempts(attempt.current);
                        recordLayoutWrite(draft, {
                          namespaceId: world.org.slug,
                          namespace: world.org.slug,
                        });
                        session.setHomeLayout(draft);
                        setEditing(false);
                      }
                    : undefined,
                onItemsChange: (items) => {
                  const next = { ...draft, items };
                  setDraft(next);
                  attempt.current += 1;
                  setSaveAttempts(attempt.current);
                  recordLayoutWrite(next, {
                    namespaceId: world.org.slug,
                    namespace: world.org.slug,
                  });
                  return true;
                },
                onSave: () => undefined,
                onCancel: () => {
                  setEditing(false);
                },
                onReset: setDraft,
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
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog", { name: "Edit layout" });
    await userEvent.click(
      within(dialog).getByRole("switch", { name: "My goals" }),
    );
    await expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Couldn’t save this change. Try again.",
    );
    await expect(recordLayoutWrite).toHaveBeenCalledTimes(1);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Retry" }),
    );
    await waitFor(() => expect(recordLayoutWrite).toHaveBeenCalledTimes(2));
  },
};

function StorageLayoutStory() {
  const [editing, setEditing] = useState(false);
  const layout = {
    ...homeData.layout,
    items: [
      { ...widget("storage", "L"), subjectSpaceId: "crew", scope: ["crew"] },
    ],
  };
  return (
    <HomePageView
      {...homeProps()}
      canSeeStorage
      canEdit
      layout={layout}
      queue={{ requests: [] }}
      onStartEdit={() => {
        setEditing(true);
      }}
      edit={
        editing
          ? {
              layout,
              onCancel: () => {
                setEditing(false);
              },
              onItemsChange: () => false,
              onSave: () => false,
              onReset: () => undefined,
              onAdd: () => false,
            }
          : undefined
      }
    />
  );
}

function HomeStorageTrimStory({ phone }: { phone?: boolean }) {
  const [open, setOpen] = useState(true);
  const space = requiredFixture(
    homeData.spaces.find(({ id }) => id === "crew"),
    "Crew launch space",
  );
  const data = homeProps();
  const storage = homeData.widgets.storage;
  const { usage, parts } = shownStorage(
    storage?.usage,
    storage?.breakdowns?.find(({ spaceIds }) => spaceIds[0] === space.id),
  );
  return (
    <HomePageView
      {...data}
      phone={phone}
      layout={{
        ...homeData.layout,
        items: [{ ...widget("storage", "M"), subjectSpaceId: space.id }],
      }}
      queue={{ requests: [] }}
      widgets={{
        ...data.widgets,
        storage: {
          ...storage,
          spaces: [
            {
              id: space.id,
              name: space.name,
              usage: usage ?? world.storage,
              parts: parts ?? [],
              trim: {
                onOpen: () => {
                  setOpen(true);
                },
              },
            },
          ],
        },
      }}
      trimDialog={
        open && (
          <TrimOlderVersionsDialog
            phone={phone}
            preview={{
              gb: 1.4,
              versions: 84,
              newest: 37,
              protected: 3,
              more: false,
            }}
            onConfirm={() => {
              setOpen(false);
            }}
            onClose={() => {
              setOpen(false);
            }}
          />
        )
      }
    />
  );
}

export const StorageTrim: Story = {
  ...story("lead", false, "Trim older versions on Home"),
  render: ({ phone }) => <HomeStorageTrimStory phone={phone} />,
};

export const StorageTrimPhone: Story = {
  ...StorageTrim,
  ...story("lead", true, "Trim older versions on Home on a phone"),
  render: StorageTrim.render,
};

export const StorageByGoal: Story = {
  ...story("lead", false, "Storage split by goal"),
  render: () => <StorageLayoutStory />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "Edit layout" }));
    const editor = within(
      await page.findByRole("dialog", { name: "Edit layout" }),
    );
    await userEvent.click(
      await editor.findByRole("button", { name: /Storage.*options/u }),
    );
    await userEvent.click(
      await page.findByRole("menuitemradio", { name: "Split by goal" }),
    );
    await userEvent.keyboard("{Escape}");
    const goal = requiredFixture(
      homeData.goals.find(({ key }) => key === "G-1"),
      "Crew launch goal",
    );
    const card = requiredFixture(
      canvas.getByRole("heading", { name: "Storage" }).closest("section"),
      "Storage card",
    );
    const rows = within(card).getAllByRole("listitem");
    await expect(rows).toHaveLength(3);
    await expect(rows[0]).toHaveTextContent(`${goal.name}26 GB`);
    await expect(rows[1]).toHaveTextContent("2 more27 GB");
    await expect(rows[2]).toHaveTextContent("Other spaces147 GB");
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
  name: "Home opens Files for the Crew FAQ task",
  render: () => <HomeResultFilesSession />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const heading = await page.findByRole("heading", {
      name: "Latest results",
    });
    const results = within(
      requiredFixture(heading.closest("section"), "Latest results card"),
    );
    await userEvent.click(
      await results.findByRole("button", { name: /Crew FAQ and emails/u }),
    );
    await expect(
      await page.findByRole("heading", { name: "Files" }),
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
