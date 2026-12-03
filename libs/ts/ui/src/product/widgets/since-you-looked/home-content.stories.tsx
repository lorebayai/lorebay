import type { Meta, StoryObj } from "@storybook/react-vite";
import { fn } from "storybook/test";
import { Card } from "../../../primitives/card";
import { world } from "../../story-data/world";
import {
  HomeSinceYouLooked,
  type HomeSinceYouLookedProps,
} from "./home-content";
import {
  storySinceYouLookedHome,
  storySinceYouLookedWorstCase,
} from "./since-you-looked.fixtures";
import type { SinceYouLookedCounts } from "./since-you-looked";

const kinds = [
  "goal",
  "result",
  "answer",
  "knowledge",
  "people-and-scratchpads",
] as const;
const parts = (counts: SinceYouLookedCounts) =>
  kinds.map((kind) => counts[kind] ?? 0);
const spaceHref = (id: string) => `/${world.org.slug}/${id}`;
const spaces = world.spaces.map((space) => ({
  ...space,
  href: spaceHref(space.id),
}));
const people = [...world.agents.slice(0, 1), ...world.people.slice(1, 3)];

const changes: HomeSinceYouLookedProps["changes"] =
  storySinceYouLookedHome.changes.map(({ id, counts }) => ({
    space: id,
    parts: parts(counts),
    people,
  }));
const byGoal: HomeSinceYouLookedProps["changes"] =
  storySinceYouLookedHome.changes.flatMap((change) =>
    (change.goals ?? []).map(({ id, name, counts }) => ({
      space: change.id,
      parts: parts(counts),
      people,
      goal: { key: id, name, href: `${spaceHref(change.id)}/goals/${id}` },
    })),
  );
const worstSpaces = storySinceYouLookedWorstCase.changes.map(
  ({ id, name }) => ({ id, name, href: spaceHref(id) }),
);
const worstChanges = storySinceYouLookedWorstCase.changes.map(
  ({ id, counts }) => ({ space: id, parts: parts(counts), people }),
);

const meta = {
  title: "Product/Widgets/Since you looked/Home content",
  component: HomeSinceYouLooked,
  args: {
    changes,
    spaces,
    activityHref: (id) => `${spaceHref(id)}/activity`,
    phone: false,
    onOpen: fn(),
  },
  render: (args) => (
    <Card>
      <HomeSinceYouLooked {...args} />
    </Card>
  ),
} satisfies Meta<typeof HomeSinceYouLooked>;
export default meta;
type Story = StoryObj<typeof meta>;

export const BySpace: Story = {};
export const ByGoal: Story = {
  args: { changes: byGoal, showKinds: true, limit: 8 },
};
export const Empty: Story = { args: { changes: [] } };
export const WorstCase: Story = {
  args: {
    changes: worstChanges,
    spaces: worstSpaces,
    showKinds: true,
    limit: 8,
  },
};

export const Phone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const ByGoalPhone: Story = {
  ...Phone,
  args: { ...ByGoal.args, phone: true },
};
export const EmptyPhone: Story = {
  ...Phone,
  args: { ...Empty.args, phone: true },
};
export const WorstCasePhone: Story = {
  ...Phone,
  args: { ...WorstCase.args, phone: true },
};
