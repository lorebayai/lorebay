import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ReactNode } from "react";
import { fn } from "storybook/test";
import { formats } from "../../../format";
import { Card } from "../../../primitives/card";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import { agent, world } from "../../story-data/world";
import type { AgentSpendRecord } from "../agent-spend/agent-spend";
import {
  storyAgentSpendInput,
  storyAgentSpendKnownIntervalOnly,
  storyAgentSpendKnownIntervals,
  storyAgentSpendPartialInterval,
} from "../agent-spend/agent-spend.fixtures";
import { HomeAgentSpend } from "../agent-spend/home-content";
import { storyAskedByYouInput } from "../asked-by-you/asked-by-you.fixtures";
import {
  HomeAskedByYou,
  type HomeAskedByYouRecord,
} from "../asked-by-you/home-content";
import { HomeAtWork } from "../at-work-now/home-content";
import { DoneLatelyFigure } from "../done-lately/done-lately";
import { storyDoneLatelyHome } from "../done-lately/done-lately.fixtures";
import { HomeDoneLately, type HomeOutcome } from "../done-lately/home-content";
import { storyGetStartedHome } from "../get-started/get-started.fixtures";
import { HomeGetStarted } from "../get-started/home-content";
import { HomeGoals } from "../goals/home-content";
import {
  HomeLatestResults,
  type ResultCard,
} from "../latest-results/home-content";
import {
  storyLatestResults,
  storyLatestResultsInput,
} from "../latest-results/latest-results.fixtures";
import { HomeLiveNow } from "../live-now/home-content";
import { storyLiveNowInput } from "../live-now/live-now.fixtures";
import { HomeStorage } from "../storage/home-content";
import {
  storyStorageInOps,
  storyStorageNearLimit,
  storyStorageNoLimit,
  storyStoragePastLimit,
  storyStorageWorstCase,
} from "../storage/storage.fixtures";
import { HomeThisWeek } from "../this-week/home-content";
import storyStyles from "./home-content.stories.module.css";
import {
  RequestCounts,
  WidgetBody,
  type HomeAgent,
  type HomeContributor,
} from "./index";

const meta = {
  title: "Product/Widgets/Home content",
  parameters: { layout: "padded" },
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const today = "2026-12-04";
const asOf = Date.parse(`${today}T12:00:00Z`);
const spacePath = (id: string) => `/${world.org.slug}/${id}`;
const spaces = world.spaces.map((space) => ({
  ...space,
  href: spacePath(space.id),
}));
const goals = world.goals.map((goal) => ({
  ...goal,
  due: new Date(`${goal.due}, 2026 UTC`).toISOString().slice(0, 10),
}));
const contributors = Object.fromEntries<HomeContributor>(
  world.agents.map(({ name, harness, tint }) => [
    name,
    { name, harness, tint },
  ]),
);
const agentRows = world.agents.slice(0, 3).map((agent): HomeAgent => ({
  ...agent,
  state: "Working",
}));
const latestResults = storyLatestResults.map((result, index): ResultCard => ({
  id: result.id,
  title: result.title,
  agent: result.agent.name,
  agentId: result.agent.name,
  harness: agent(result.agent.name)?.harness,
  spaceId: result.space.id,
  href: result.href,
  cover: /csv|sheet/i.test(result.file.kind) ? "grid" : "page",
  state: result.review,
  age: result.age,
  deliveredOn: result.deliveredOn,
  reviewer: result.waitsOnId === storyLatestResultsInput.readerId,
  ageMinutes: result.ageMinutes,
  goal: result.goal,
  file: result.file.name,
  ...(index === 1 && world.people[0]
    ? {
        cantOpenNotice: `${world.people[0].name} can't open this · Nov 18`,
      }
    : {}),
}));
const live = storyLiveNowInput(asOf)
  .items.filter(({ kind }) => kind !== "quiet")
  .map((item) => ({
    key: item.key,
    title: item.title,
    spaceId: item.spaceId,
    agent: item.agent.name,
    headline: item.headline,
    age: formats("en").age((asOf - item.reportedAt) / 60_000),
    viewers: item.viewers?.map(({ name }) => name) ?? [],
    tasks: item.kind === "goal" ? item.tasks : [],
    startedAt: item.startedAt,
    reportedAt: item.reportedAt,
    href: `${spacePath(item.spaceId)}/goals/${item.key}/live`,
  }));
function Surface({
  title,
  phone,
  preview,
  children,
}: {
  title: string;
  phone?: boolean;
  preview?: boolean;
  children: ReactNode;
}) {
  return (
    <Card className={storyStyles.surface}>
      <h2>{title}</h2>
      <WidgetBody phone={phone} preview={preview}>
        {children}
      </WidgetBody>
    </Card>
  );
}

const shared = {
  spaces,
  contributors,
  onOpen: fn(),
  size: "L",
  phone: false,
} as const;

export const Goals: Story = {
  render: () => (
    <Surface title="My goals">
      <HomeGoals
        spaces={spaces}
        goals={goals}
        day={today}
        onOpen={shared.onOpen}
        detail
      />
    </Surface>
  ),
};
export const AtWork: Story = {
  render: () => (
    <Surface title="My agents">
      <HomeAtWork
        spaces={spaces}
        agents={agentRows}
        requests={[]}
        onOpen={shared.onOpen}
        detail
      />
    </Surface>
  ),
};
export const LatestResults: Story = {
  render: () => (
    <Surface title="Latest results">
      <HomeLatestResults
        {...shared}
        data={{
          latestResults,
          today: storyLatestResultsInput.today,
          historicalArrivals: storyLatestResultsInput.historicalArrivals,
        }}
      />
    </Surface>
  ),
};
export const LatestResultsFullList: Story = {
  render: () => (
    <Surface title="Latest results (all)">
      <HomeLatestResults
        {...shared}
        fullList
        data={{
          latestResults,
          today: storyLatestResultsInput.today,
          historicalArrivals: storyLatestResultsInput.historicalArrivals,
        }}
      />
    </Surface>
  ),
};
export const LatestResultsPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Surface title="Latest results" phone>
      <HomeLatestResults
        {...shared}
        size="M"
        phone
        data={{
          latestResults,
          today: storyLatestResultsInput.today,
          historicalArrivals: storyLatestResultsInput.historicalArrivals,
        }}
      />
    </Surface>
  ),
};
export const ThisWeek: Story = {
  render: () => (
    <Surface title="This week">
      <HomeThisWeek
        {...shared}
        goals={goals}
        data={{ today, asOf, allGoals: goals, galleryRequests: [] }}
      />
    </Surface>
  ),
};
export const LiveNow: Story = {
  render: () => (
    <Surface title="Live now">
      <HomeLiveNow {...shared} data={{ live, galleryRequests: [] }} />
    </Surface>
  ),
};
function AgentSpendScene({
  readerId,
  records,
  phone = false,
}: {
  readerId: "alex" | "priya";
  records: readonly AgentSpendRecord[];
  phone?: boolean;
}) {
  const reader = world.people.find(({ id }) => id === readerId);
  const ownedAgents = world.agents.filter(
    ({ sponsor }) => sponsor === reader?.name,
  );
  return (
    <Surface title="Agent spend" phone={phone}>
      <HomeAgentSpend
        {...shared}
        size={phone ? "S" : "L"}
        phone={phone}
        data={{
          spend: records.map((record) => ({
            id: record.id,
            name: record.agent.name,
            space: record.spaceId,
            record,
            visible: ownedAgents.some(({ id }) => id === record.id),
          })),
          spendDays: storyAgentSpendInput.days,
          spendBudgets: storyAgentSpendInput.budgets.filter(({ spaceId }) =>
            ownedAgents.some(({ space }) => space === spaceId),
          ),
        }}
      />
    </Surface>
  );
}

export const AgentSpend: Story = {
  render: () => (
    <AgentSpendScene readerId="alex" records={storyAgentSpendInput.records} />
  ),
};
export const AgentSpendPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <AgentSpendScene
      readerId="alex"
      records={storyAgentSpendInput.records}
      phone
    />
  ),
};
export const AgentSpendKnownIntervals: Story = {
  name: "Agent spend, closed interval on Alex's Home",
  render: () => (
    <AgentSpendScene readerId="alex" records={storyAgentSpendKnownIntervals} />
  ),
};
export const AgentSpendKnownIntervalsPhone: Story = {
  name: "Agent spend, closed interval on Alex's Home phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <AgentSpendScene
      readerId="alex"
      records={storyAgentSpendKnownIntervals}
      phone
    />
  ),
};
export const AgentSpendOpenInterval: Story = {
  name: "Agent spend, open interval on Priya's Home",
  render: () => (
    <AgentSpendScene readerId="priya" records={storyAgentSpendKnownIntervals} />
  ),
};
export const AgentSpendOpenIntervalPhone: Story = {
  name: "Agent spend, open interval on Priya's Home phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <AgentSpendScene
      readerId="priya"
      records={storyAgentSpendKnownIntervals}
      phone
    />
  ),
};
export const AgentSpendKnownIntervalOnly: Story = {
  render: () => (
    <AgentSpendScene
      readerId="priya"
      records={storyAgentSpendKnownIntervalOnly}
    />
  ),
};
export const AgentSpendPartialInterval: Story = {
  render: () => (
    <AgentSpendScene
      readerId="priya"
      records={storyAgentSpendPartialInterval}
    />
  ),
};
export const EightWeekOutcomes: Story = {
  render: () => (
    <Surface title="Done lately">
      <DoneLatelyFigure input={storyDoneLatelyHome} compact />
    </Surface>
  ),
};

const people = Object.fromEntries<HomeContributor>(
  world.people.map(({ name, initial }) => [name, { name, initial }]),
);
const dueKinds = new Set(["Question", "Approval", "Review", "Goal decision"]);
const askedRecords = storyAskedByYouInput.records
  .flatMap(
    ({
      id,
      question,
      kind,
      recipient,
      age,
      ageMinutes,
      target,
      space,
    }): HomeAskedByYouRecord[] =>
      dueKinds.has(kind)
        ? [
            {
              id,
              title: question,
              recipient: recipient.name,
              kind: kind as HomeAskedByYouRecord["kind"],
              age,
              ageMinutes,
              detail: target?.label ?? space.name,
              href: `${spacePath(space.id)}?request=${id}`,
            },
          ]
        : [],
  )
  .sort((a, b) => b.ageMinutes - a.ageMinutes);
const askedProps = {
  records: askedRecords,
  contributors: people,
  onOpen: shared.onOpen,
};
const phoneViewport = {
  viewport: { value: "phone", isRotated: false },
} as const;

export const AskedByYou: Story = {
  render: () => (
    <Surface title="Asked by you">
      <HomeAskedByYou {...askedProps} size="S" phone={false} />
    </Surface>
  ),
};
export const AskedByYouGrouped: Story = {
  render: () => (
    <Surface title="Asked by you">
      <HomeAskedByYou {...askedProps} size="L" phone={false} fullList />
    </Surface>
  ),
};
export const AskedByYouPhone: Story = {
  globals: phoneViewport,
  render: () => (
    <Surface title="Asked by you" phone>
      <HomeAskedByYou {...askedProps} size="M" phone />
    </Surface>
  ),
};

const outcomeRecords: HomeOutcome[] = [
  ...storyDoneLatelyHome.results.map((result): HomeOutcome => ({
    kind: "result",
    id: result.id,
    title: result.title,
    actor: result.acceptedBy,
    detail: result.space.name,
    href: `${spacePath(result.space.id)}/results/${result.id}`,
  })),
  ...storyDoneLatelyHome.goals.map((goal): HomeOutcome => ({
    kind: "goal",
    id: goal.id,
    title: goal.title,
    spaceName: goal.space.name,
  })),
];
const outcomeProps = {
  input: storyDoneLatelyHome,
  records: outcomeRecords,
  contributors: people,
  onOpen: shared.onOpen,
};

export const DoneLately: Story = {
  render: () => (
    <Surface title="Done lately">
      <HomeDoneLately {...outcomeProps} size="L" phone={false} />
    </Surface>
  ),
};
export const DoneLatelyDetail: Story = {
  render: () => (
    <Surface title="Done lately">
      <HomeDoneLately {...outcomeProps} size="L" phone={false} fullList />
    </Surface>
  ),
};
export const DoneLatelyGoalsOnly: Story = {
  render: () => (
    <Surface title="Done lately">
      <HomeDoneLately {...outcomeProps} size="L" phone={false} kind="goal" />
    </Surface>
  ),
};
export const DoneLatelyPhone: Story = {
  globals: phoneViewport,
  render: () => (
    <Surface title="Done lately" phone>
      <HomeDoneLately {...outcomeProps} size="M" phone />
    </Surface>
  ),
};

const hideSetup = fn();
const setupProps = {
  onConnect: () => {
    shared.onOpen(
      "Connect your tool",
      "Paste the join prompt",
      storyGetStartedHome.connectHref,
    );
  },
  onSetGoal: () => {
    shared.onOpen("Set a goal", undefined, storyGetStartedHome.goalHref);
  },
  onHide: hideSetup,
};

export const GetStarted: Story = {
  render: () => (
    <Surface title="Get started">
      <HomeGetStarted {...setupProps} />
    </Surface>
  ),
};
export const GetStartedWithSetupCardLine: Story = {
  render: () => (
    <Surface title="Get started">
      <HomeGetStarted
        {...setupProps}
        setupCardLine={<SlotPlaceholder name="setupCardLine" />}
      />
    </Surface>
  ),
};
export const GetStartedPreview: Story = {
  render: () => (
    <Surface title="Get started" preview>
      <HomeGetStarted {...setupProps} preview />
    </Surface>
  ),
};

const longTitle = world.worstCase.org.name;
const storageParts = storyStorageInOps.breakdowns.find(({ spaceIds }) =>
  spaceIds.includes(storyStorageInOps.spaceId),
)?.parts;

export const Storage: Story = {
  render: () => (
    <Surface title="Storage">
      <HomeStorage
        usage={storyStorageInOps.usage}
        parts={storageParts}
        size="L"
        phone={false}
      />
    </Surface>
  ),
};
const goalStorage = new Map([
  ["G-1", 26],
  ["G-5", 16],
]);
const goalStorageParts = [
  ...world.goals.flatMap(({ key, name, space }) => {
    const gb = goalStorage.get(key);
    return space === "crew" && gb !== undefined
      ? [{ id: key, label: name, gb }]
      : [];
  }),
  { id: "unassigned", label: "Files outside a goal", gb: 11 },
  { id: "other", label: "Other spaces", gb: 147 },
];

export const StorageByGoal: Story = {
  render: () => (
    <Surface title="Storage">
      <HomeStorage
        usage={storyStorageInOps.usage}
        parts={goalStorageParts}
        size="L"
        phone={false}
      />
    </Surface>
  ),
};
const manyGoalParts = [
  ...[96, 64, 48, 36, 28, 24, 20, 16, 14, 11.4, 9, 7].map((gb, index) => ({
    id: `G-${String(index + 1)}`,
    label: `${longTitle} ${String(index + 1)}`,
    gb,
  })),
  { id: "other", label: "Other spaces", gb: 150 },
];

export const StorageManyGoals: Story = {
  render: () => (
    <Surface title="Storage">
      <HomeStorage
        usage={storyStoragePastLimit.usage}
        parts={manyGoalParts}
        size="M"
        phone={false}
      />
    </Surface>
  ),
};
export const StorageNearLimitSmall: Story = {
  render: () => (
    <Surface title="Storage">
      <HomeStorage
        usage={storyStorageNearLimit.usage}
        parts={storyStorageNearLimit.breakdowns[0]?.parts}
        size="S"
        phone={false}
      />
    </Surface>
  ),
};
export const StoragePhone: Story = {
  globals: phoneViewport,
  render: () => (
    <Surface title="Storage" phone>
      <HomeStorage
        usage={storyStorageWorstCase.usage}
        parts={storyStorageWorstCase.breakdowns[0]?.parts}
        size="M"
        phone
      />
    </Surface>
  ),
};
export const StorageNoLimit: Story = {
  render: () => (
    <Surface title="Storage">
      <HomeStorage
        usage={storyStorageNoLimit.usage}
        parts={storyStorageNoLimit.breakdowns[0]?.parts}
        size="M"
        phone={false}
      />
    </Surface>
  ),
};
export const StorageNoLimitPhone: Story = {
  globals: phoneViewport,
  render: () => (
    <Surface title="Storage" phone>
      <HomeStorage
        usage={storyStorageNoLimit.usage}
        parts={storyStorageNoLimit.breakdowns[0]?.parts}
        size="M"
        phone
      />
    </Surface>
  ),
};
export const StorageEmpty: Story = {
  render: () => (
    <Surface title="Storage">
      <HomeStorage size="M" phone={false} />
    </Surface>
  ),
};

export const NarrowAndLong: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={storyStyles.narrow}>
      <Surface title="My goals">
        <HomeGoals
          spaces={spaces}
          goals={goals
            .slice(0, 1)
            .map((goal) => ({ ...goal, name: longTitle }))}
          day={today}
          onOpen={shared.onOpen}
          phone
        />
      </Surface>
      <Surface title="My agents">
        <HomeAtWork
          spaces={spaces}
          agents={agentRows
            .slice(0, 1)
            .map((agent) => ({ ...agent, ...world.worstCase.agent }))}
          requests={[]}
          onOpen={shared.onOpen}
          phone
        />
      </Surface>
      <Surface title="Latest results">
        <HomeLatestResults
          {...shared}
          phone
          data={{
            latestResults: latestResults.map((record) => ({
              ...record,
              title: longTitle,
            })),
          }}
        />
      </Surface>
    </div>
  ),
};

export const OpenRequestCounts: Story = {
  render: () => (
    <Card>
      <RequestCounts
        counts={[
          { label: "to answer", count: 2 },
          { label: "to review", count: 1 },
        ]}
      />
    </Card>
  ),
};

export const LongOpenRequestCounts: Story = {
  render: () => (
    <Card>
      <RequestCounts
        counts={[
          { label: "internationale Kundenanfragen beantworten", count: 134 },
          { label: "طلبات تحتاج إلى المراجعة", count: 57 },
        ]}
      />
    </Card>
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};
