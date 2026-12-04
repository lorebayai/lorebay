import {
  Activity,
  BookOpen,
  Bot,
  Calendar,
  CheckCheck,
  CircleCheck,
  Coins,
  Eye,
  FileText,
  Flag,
  HardDrive,
  History,
  Hourglass,
  Inbox,
  ListChecks,
  Newspaper,
  Pin,
  Plug,
  Radio,
  Send,
  Target,
  Undo2,
  Unlink,
  Users,
} from "lucide-react";
import { useState } from "react";
import { fn } from "storybook/test";
import {
  WidgetGallery,
  type WidgetGalleryGroup,
  type WidgetGalleryTemplate,
} from "../../patterns/widget-gallery";
import type {
  WidgetGridDefinition,
  WidgetGridGallery,
  WidgetGridItemInput,
  WidgetGridProps,
  WidgetGridValue,
} from "../../patterns/widget-grid";
import { useWidgetGridFeedback } from "../../patterns/widget-grid/widget-grid-feedback";
import { world } from "../story-data/world";
import { AgentSpend } from "../widgets/agent-spend";
import { storyAgentSpendInput } from "../widgets/agent-spend/agent-spend.fixtures";
import { AskedByYou } from "../widgets/asked-by-you";
import { storyAskedByYouInput } from "../widgets/asked-by-you/asked-by-you.fixtures";
import { AtWorkNow } from "../widgets/at-work-now";
import { storyAtWorkNowInput } from "../widgets/at-work-now/at-work-now.fixtures";
import { CantOpen } from "../widgets/cant-open";
import {
  storyCantOpenInput,
  storyCantOpenInOps,
} from "../widgets/cant-open/cant-open.fixtures";
import { ConnectedTools } from "../widgets/connected-tools";
import { renderConnectedToolsToast } from "../widgets/connected-tools/connected-tools-feedback";
import {
  storyConnectedToolsHome,
  storyConnectedToolsGallery,
} from "../widgets/connected-tools/connected-tools.fixtures";
import { Deadlines } from "../widgets/deadlines";
import { storyDeadlinesInput } from "../widgets/deadlines/deadlines.fixtures";
import { DoneLately, isDoneLatelyHidden } from "../widgets/done-lately";
import {
  storyDoneLatelyHome,
  storyDoneLatelyGallery,
} from "../widgets/done-lately/done-lately.fixtures";
import { EvidenceForChecks } from "../widgets/evidence-for-checks";
import { storyEvidenceForChecksInOps } from "../widgets/evidence-for-checks/evidence-for-checks.fixtures";
import { Feed } from "../widgets/feed";
import { storyFeedHome, storyFeedInOps } from "../widgets/feed/feed.fixtures";
import {
  isGetStartedHidden,
  useGetStartedVisibility,
} from "../widgets/get-started";
import { GetStartedCopyExample } from "../widgets/get-started/get-started-copy.example";
import {
  storyGetStartedHome,
  storyGetStartedGallery,
} from "../widgets/get-started/get-started.fixtures";
import { Goals } from "../widgets/goals";
import { storyGoalsInput } from "../widgets/goals/goals.fixtures";
import { KnowledgeHealth } from "../widgets/knowledge-health";
import { storyKnowledgeHealthInput } from "../widgets/knowledge-health/knowledge-health.fixtures";
import { KnowledgeToReview } from "../widgets/knowledge-to-review";
import {
  storyKnowledgeToReviewInput,
  storyKnowledgeToReviewWaitingOnReader,
} from "../widgets/knowledge-to-review/knowledge-to-review.fixtures";
import { LatestResults } from "../widgets/latest-results";
import {
  storyLatestResultsInput,
  storyLatestResultsInOps,
} from "../widgets/latest-results/latest-results.fixtures";
import { LiveNow } from "../widgets/live-now";
import { storyLiveNowInput } from "../widgets/live-now/live-now.fixtures";
import { MyAgents } from "../widgets/my-agents";
import { storyMyAgentsHome } from "../widgets/my-agents/my-agents.fixtures";
import { MyGoals } from "../widgets/my-goals";
import {
  storyGoals,
  storyViewerId,
} from "../widgets/my-goals/my-goals.fixtures";
import { Pinned } from "../widgets/pinned";
import { storyPinnedInput } from "../widgets/pinned/pinned.fixtures";
import { ReturnedAndFailed } from "../widgets/returned-and-failed";
import { storyReturnedAndFailedInput } from "../widgets/returned-and-failed/returned-and-failed.fixtures";
import { SinceYouLooked } from "../widgets/since-you-looked";
import {
  storySinceYouLookedHome,
  storySinceYouLookedInOps,
} from "../widgets/since-you-looked/since-you-looked.fixtures";
import { Storage } from "../widgets/storage";
import {
  storyStorageInput,
  storyStorageInOps,
} from "../widgets/storage/storage.fixtures";
import { ThisWeek } from "../widgets/this-week";
import { storyThisWeekHome } from "../widgets/this-week/this-week.fixtures";
import { ToReview } from "../widgets/to-review";
import { storyToReviewInOps } from "../widgets/to-review/to-review.fixtures";
import { WaitingOnPeople } from "../widgets/waiting-on-people";
import { storyWaitingOnPeopleOverviewInput } from "../widgets/waiting-on-people/waiting-on-people.fixtures";
import { WaitingOnYou } from "../widgets/waiting-on-you";
import { storyWaitingOnYouInput } from "../widgets/waiting-on-you/waiting-on-you.fixtures";

type BoardContext = "home" | "overview";

function layout(
  items: readonly (readonly [string, WidgetGridItemInput["size"]])[],
) {
  return items.map(([id, size]) => ({ id, size }));
}

function template(
  id: string,
  name: string,
  description: string,
  ...items: Parameters<typeof layout>[0]
): WidgetGalleryTemplate {
  return { id, name, description, items: layout(items) };
}

const leadGoals = template(
  "lead-goals",
  "Lead goals",
  "Track goals and budget",
  ["my-goals", "L"],
  ["waiting-on-you", "M"],
  ["since-you-looked", "S"],
  ["agent-spend", "M"],
  ["done-lately", "S"],
);

const goalPush = template(
  "goal-push",
  "Goal push",
  "Goals with deadlines",
  ["goals", "L"],
  ["waiting-on-people", "M"],
  ["since-you-looked", "S"],
  ["deadlines", "M"],
  ["agent-spend", "S"],
  ["latest-results", "L"],
);

export const boardTemplates = {
  home: [
    template(
      "balanced",
      "Balanced",
      "A bit of everything",
      ["waiting-on-you", "M"],
      ["this-week", "S"],
      ["my-goals", "M"],
      ["latest-results", "S"],
      ["my-agents", "M"],
      ["since-you-looked", "S"],
    ),
    template(
      "decide",
      "Decide",
      "Focus on answers",
      ["waiting-on-you", "L"],
      ["this-week", "M"],
      ["since-you-looked", "S"],
      ["asked-by-you", "M"],
      ["latest-results", "S"],
    ),
    leadGoals,
    template(
      "run-agents",
      "Run agents",
      "Watch your agents work",
      ["my-agents", "L"],
      ["live-now", "M"],
      ["waiting-on-you", "S"],
      ["latest-results", "M"],
      ["agent-spend", "S"],
    ),
    template(
      "follow-along",
      "Follow along",
      "Catch up at a glance",
      ["since-you-looked", "L"],
      ["latest-results", "M"],
      ["this-week", "S"],
      ["done-lately", "L"],
    ),
  ],
  overview: [
    template(
      "balanced",
      "Balanced",
      "For any purpose",
      ["goals", "M"],
      ["deadlines", "S"],
      ["waiting-on-people", "M"],
      ["since-you-looked", "S"],
      ["at-work-now", "M"],
      ["feed", "S"],
    ),
    goalPush,
    template(
      "operations",
      "Operations",
      "Standing goals",
      ["at-work-now", "L"],
      ["goals", "M"],
      ["returned-and-failed", "S"],
      ["agent-spend", "M"],
      ["latest-results", "S"],
    ),
    template(
      "knowledge-hub",
      "Knowledge hub",
      "Guidance others rely on",
      ["knowledge-health", "L"],
      ["waiting-on-people", "M"],
      ["feed", "S"],
      ["pinned", "M"],
      ["latest-results", "S"],
    ),
    template(
      "showcase",
      "Showcase",
      "Followed by viewers",
      ["latest-results", "L"],
      ["goals", "M"],
      ["deadlines", "S"],
      ["feed", "L"],
    ),
  ],
} satisfies Record<BoardContext, readonly WidgetGalleryTemplate[]>;

function savedLayout(
  templateId: string,
  items: readonly WidgetGridItemInput[],
  revision?: number,
): WidgetGridValue {
  return {
    templateId,
    revision,
    items: items.map((item) => ({ ...item, key: item.id })),
  };
}

export const homeLayout = savedLayout(leadGoals.id, leadGoals.items);
export const opsLayout = savedLayout(goalPush.id, goalPush.items, 1);
export const opsLatestLayout = savedLayout(
  goalPush.id,
  layout([
    ["goals", "L"],
    ["deadlines", "M"],
    ["since-you-looked", "S"],
    ["waiting-on-people", "M"],
    ["latest-results", "S"],
  ]),
  2,
);

export const boardSpaces = world.spaces.map(({ id, name }) => ({
  id,
  label: name,
}));
const ops = world.spaces.find(({ id }) => id === "research");
if (!ops) throw new Error("The widget gallery requires a sample space.");
export const opsSpace = ops;
const opsRoot = `/spaces/${opsSpace.id}`;
const opsScope = [opsSpace.id];
const opsRequests = { href: `${opsRoot}/requests` };
const recordAnswer = fn();

function openRequest(destination: string, id: string) {
  window.location.assign(`${destination}?request=${encodeURIComponent(id)}`);
}

const galleryGroups = [
  {
    id: "attention",
    title: "Attention",
    question: "What is waiting on me?",
    home: ["waiting-on-you", "asked-by-you", "this-week"],
    overview: ["waiting-on-people", "deadlines", "to-review"],
  },
  {
    id: "outcomes",
    title: "Outcomes",
    question: "Are my goals getting done?",
    home: ["my-goals", "done-lately", "latest-results"],
    overview: [
      "goals",
      "latest-results",
      "returned-and-failed",
      "evidence-for-checks",
    ],
  },
  {
    id: "agents",
    title: "Agents",
    question: "What are my agents doing?",
    home: ["my-agents", "live-now", "agent-spend"],
    overview: ["at-work-now", "live-now", "agent-spend"],
  },
  {
    id: "catch-up",
    title: "Catch-up",
    question: "What changed while I was away?",
    home: ["since-you-looked", "feed"],
    overview: ["since-you-looked", "feed"],
  },
  {
    id: "knowledge",
    title: "Knowledge",
    question: "Is the knowledge I rely on sound?",
    home: ["knowledge-to-review"],
    overview: ["knowledge-health"],
  },
  {
    id: "shortcuts",
    title: "Shortcuts",
    question: "Where do I go next?",
    home: ["pinned", "get-started"],
    overview: ["pinned"],
  },
  {
    id: "upkeep",
    title: "Upkeep",
    question: "Is it sound and within its limits?",
    home: ["connected-tools", "cant-open", "storage"],
    overview: ["cant-open", "storage"],
  },
] as const;

export const knowledgeSuggestion = {
  id: "knowledge-to-review",
  title: "Knowledge to review",
  icon: BookOpen,
  detail: `${String(storyKnowledgeToReviewWaitingOnReader)} proposals wait on you.`,
};

function definition(
  title: string,
  icon: WidgetGridDefinition["icon"],
  render: WidgetGridDefinition["render"],
): WidgetGridDefinition {
  return { title, icon, render };
}

type BoardFeedback = NonNullable<WidgetGridProps["feedback"]>;

export function useBoardWidgets(
  context: BoardContext,
  onAddToHome?: (
    widget: string,
    notify: ReturnType<typeof useWidgetGridFeedback>["notify"],
  ) => void,
) {
  const visibility = useGetStartedVisibility({
    eligible: !isGetStartedHidden({ step: storyGetStartedHome.step }),
  });
  const [liveNow] = useState(() => storyLiveNowInput());
  const feedback: BoardFeedback = {
    toaster: visibility.boardFeedback.toaster,
    renderToast: (notification, state) =>
      visibility.boardFeedback.renderToast?.(notification, state) ??
      renderConnectedToolsToast(notification, state),
  };

  const { notify } = useWidgetGridFeedback(feedback.toaster);

  function registry(preview: boolean) {
    const home = context === "home";
    const prefix = home ? "" : opsRoot;
    const doneLately = preview ? storyDoneLatelyGallery : storyDoneLatelyHome;
    const connectedTools = preview
      ? storyConnectedToolsGallery
      : storyConnectedToolsHome;
    const getStarted = preview ? storyGetStartedGallery : storyGetStartedHome;

    return {
      "waiting-on-you": definition(
        "Waiting on you",
        Inbox,
        (item, { frameProps }) => (
          <WaitingOnYou
            {...storyWaitingOnYouInput}
            {...frameProps}
            scopeIds={item.scope}
            onAnswer={preview ? undefined : recordAnswer}
            onOpen={
              preview
                ? undefined
                : ({ id }) => {
                    openRequest(storyWaitingOnYouInput.seeAll.href, id);
                  }
            }
          />
        ),
      ),
      "asked-by-you": definition(
        "Asked by you",
        Send,
        (item, { frameProps }) => (
          <AskedByYou
            {...storyAskedByYouInput}
            {...frameProps}
            scopeIds={item.scope}
            seeAll={{ href: "/inbox?view=asked" }}
          />
        ),
      ),
      "this-week": definition("This week", Calendar, (item, { frameProps }) => (
        <ThisWeek
          {...storyThisWeekHome}
          {...frameProps}
          scopeIds={item.scope}
        />
      )),
      "waiting-on-people": definition(
        "Waiting on people",
        Users,
        (_, { frameProps }) => (
          <WaitingOnPeople
            {...storyWaitingOnPeopleOverviewInput}
            {...frameProps}
            seeAll={opsRequests}
            onAnswer={
              preview
                ? undefined
                : ({ id }) => {
                    openRequest(opsRequests.href, id);
                  }
            }
            onOpen={
              preview
                ? undefined
                : ({ id }) => {
                    openRequest(opsRequests.href, id);
                  }
            }
          />
        ),
      ),
      deadlines: definition("Deadlines", Hourglass, (_, { frameProps }) => (
        <Deadlines
          {...storyDeadlinesInput}
          {...frameProps}
          seeAll={{ href: `${opsRoot}/goals?view=timeline` }}
        />
      )),
      "to-review": definition("To review", Eye, (_, { frameProps }) => (
        <ToReview {...storyToReviewInOps} {...frameProps} />
      )),
      "my-goals": definition("My goals", Target, (item, { frameProps }) => (
        <MyGoals
          {...frameProps}
          goals={storyGoals.filter(
            ({ space }) =>
              !item.scope?.length || (space && item.scope.includes(space.id)),
          )}
          ownerId={storyViewerId}
          seeAll={{ href: "/goals" }}
        />
      )),
      goals: definition("Goals", Target, (_, { frameProps }) => (
        <Goals
          {...frameProps}
          goals={storyGoalsInput}
          spaceId={opsSpace.id}
          seeAll={{ href: `${opsRoot}/goals` }}
        />
      )),
      "done-lately": {
        ...definition(
          "Done lately",
          CheckCheck,
          (item, { frameProps, editing }) => (
            <DoneLately
              {...doneLately}
              {...frameProps}
              scopeIds={item.scope}
              showEmpty={editing}
            />
          ),
        ),
        isHidden: (item) =>
          isDoneLatelyHidden({ ...doneLately, scopeIds: item.scope }),
      },
      "latest-results": definition(
        "Latest results",
        FileText,
        (item, { frameProps }) => (
          <LatestResults
            {...(home ? storyLatestResultsInput : storyLatestResultsInOps)}
            {...frameProps}
            scopeIds={item.scope}
          />
        ),
      ),
      "returned-and-failed": definition(
        "Returned and failed",
        Undo2,
        (_, { frameProps }) => (
          <ReturnedAndFailed
            {...storyReturnedAndFailedInput}
            {...frameProps}
            scopeIds={opsScope}
            seeAll={{ href: `${opsRoot}/tasks` }}
          />
        ),
      ),
      "evidence-for-checks": definition(
        "Evidence for checks",
        CircleCheck,
        (_, { frameProps }) => (
          <EvidenceForChecks {...storyEvidenceForChecksInOps} {...frameProps} />
        ),
      ),
      "my-agents": definition("My agents", Bot, (item, { frameProps }) => (
        <MyAgents
          {...storyMyAgentsHome}
          {...frameProps}
          scopeIds={item.scope}
          seeAll={{ href: "/agents?view=mine" }}
        />
      )),
      "at-work-now": definition(
        "At work now",
        Activity,
        (_, { frameProps }) => (
          <AtWorkNow
            {...storyAtWorkNowInput}
            {...frameProps}
            scopeIds={opsScope}
            seeAll={{ href: `${opsRoot}/tasks` }}
          />
        ),
      ),
      "live-now": definition("Live now", Radio, (item, { frameProps }) => (
        <LiveNow
          {...liveNow}
          {...frameProps}
          scopeIds={home ? item.scope : opsScope}
          seeAll={{ href: `${prefix}/tasks?view=list` }}
        />
      )),
      "agent-spend": definition(
        "Agent spend",
        Coins,
        (item, { frameProps }) => (
          <AgentSpend
            {...storyAgentSpendInput}
            {...frameProps}
            scopeIds={home ? item.scope : opsScope}
            seeAll={{ href: `${prefix}/goals/spend` }}
          />
        ),
      ),
      "connected-tools": definition(
        "Connected tools",
        Plug,
        (item, { frameProps }) => (
          <ConnectedTools
            {...connectedTools}
            {...frameProps}
            scopeIds={item.scope}
            seeAll={{ href: "/agents/connected-tools" }}
            feedback={preview ? undefined : feedback}
            onReconnect={
              preview
                ? undefined
                : () => Promise.resolve({ status: { state: "live" } })
            }
            onDisconnect={preview ? undefined : () => undefined}
          />
        ),
      ),
      "since-you-looked": definition(
        "Since you looked",
        History,
        (item, { frameProps }) => (
          <SinceYouLooked
            {...(home ? storySinceYouLookedHome : storySinceYouLookedInOps)}
            {...frameProps}
            scopeIds={item.scope}
          />
        ),
      ),
      feed: definition("Feed", Newspaper, (item, { frameProps }) => (
        <Feed
          {...(home ? storyFeedHome : storyFeedInOps)}
          {...frameProps}
          filters={{ spaceIds: item.scope }}
        />
      )),
      "knowledge-to-review": definition(
        "Knowledge to review",
        BookOpen,
        (item, { frameProps }) => (
          <KnowledgeToReview
            {...storyKnowledgeToReviewInput}
            {...frameProps}
            scopeIds={item.scope}
            seeAll={{ href: "/knowledge?view=to-review" }}
          />
        ),
      ),
      "knowledge-health": definition(
        "Knowledge health",
        Flag,
        (_, { frameProps }) => (
          <KnowledgeHealth
            {...storyKnowledgeHealthInput}
            {...frameProps}
            seeAll={{ href: `${opsRoot}/knowledge?view=health` }}
          />
        ),
      ),
      pinned: definition("Pinned", Pin, (item, { frameProps }) => (
        <Pinned
          {...storyPinnedInput}
          {...frameProps}
          context={home ? { page: "home" } : storyPinnedInput.context}
          scopeIds={item.scope}
          seeAll={{ href: home ? "/home/pins" : `${opsRoot}/pins` }}
        />
      )),
      "get-started": {
        ...definition(
          "Get started",
          ListChecks,
          (_, { frameProps, editing }) => (
            <GetStartedCopyExample
              {...getStarted}
              {...frameProps}
              editing={editing}
              visibility={preview ? undefined : visibility}
            />
          ),
        ),
        scopeable: false,
        isHidden: () =>
          visibility.hidden || isGetStartedHidden({ step: getStarted.step }),
      },
      "cant-open": definition("Can't open", Unlink, (item, { frameProps }) => (
        <CantOpen
          {...(home ? storyCantOpenInput : storyCantOpenInOps)}
          {...frameProps}
          scopeIds={item.scope}
        />
      )),
      storage: definition("Storage", HardDrive, (item, { frameProps }) => (
        <Storage
          {...(home ? storyStorageInput : storyStorageInOps)}
          {...frameProps}
          scopeIds={item.scope}
          seeAll={{ href: `${prefix}/files` }}
        />
      )),
    } satisfies Record<string, WidgetGridDefinition>;
  }

  const entries = registry(false);
  const previews = registry(true);
  const groups: WidgetGalleryGroup[] = galleryGroups.map(
    ({ id, title, question, ...contexts }) => ({
      id,
      title,
      question,
      widgets: contexts[context].map((widgetId) => {
        const { title, icon, render } = previews[widgetId];
        return {
          id: widgetId,
          title,
          defaultSize: "M",
          renderPreview: (scope) =>
            render(
              { id: widgetId, key: widgetId, size: "S", scope },
              {
                editing: false,
                size: "S",
                frameProps: { title, icon, size: "S", headingLevel: 4 },
              },
            ),
        };
      }),
    }),
  );
  const widgets: NonNullable<WidgetGridProps["widgets"]> = Object.fromEntries(
    groups.flatMap(({ widgets }) =>
      widgets.map(({ id, title }) => {
        const entry = entries[id as keyof typeof entries];
        return [
          id,
          {
            ...entry,
            menu:
              context === "overview" &&
              onAddToHome &&
              id !== "deadlines" &&
              id !== "pinned"
                ? () => ({
                    onAddToHome: () => {
                      onAddToHome(title, notify);
                    },
                  })
                : undefined,
          } satisfies WidgetGridDefinition,
        ] as const;
      }),
    ),
  );

  return { widgets, groups, feedback };
}

export function BoardGallery({
  board,
  context,
  groups,
}: {
  board: WidgetGridGallery;
  context: BoardContext;
  groups: readonly WidgetGalleryGroup[];
}) {
  const [dismissed, setDismissed] = useState(false);
  return (
    <WidgetGallery
      board={board}
      context={context}
      groups={groups}
      templates={boardTemplates[context]}
      spaces={boardSpaces}
      suggestion={
        dismissed
          ? undefined
          : {
              ...knowledgeSuggestion,
              onDismiss: () => {
                setDismissed(true);
              },
            }
      }
    />
  );
}
