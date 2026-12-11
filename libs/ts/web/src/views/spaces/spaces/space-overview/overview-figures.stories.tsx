import type { Meta, StoryObj } from "@storybook/react-vite";
import { world } from "@lorebay/ui/story-data";
import { everySurface } from "../../../../sample/frame";
import {
  goalsFigure,
  waitingFigure,
} from "../../../../sample/space-overview-figures";
import { OverviewWidgetFrame } from "./overview-widgets";

const navigation = { namespace: world.org.slug, released: everySurface };
const day = 24 * 60;

const fourteenDays = [
  0, 0, 0, 1, 1, 2, 3, 3, 3, 3, 4, 5, 6, 6, 7, 8, 9, 10, 10, 11, 12, 13,
].map((days) => days * day + 60);
const largeCounts = {
  off: 12,
  blocked: 7,
  risk: 128,
  missing: 31,
  on: 1240,
  noagent: 3,
  proposed: 64,
};

const meta = {
  title: "Spaces/Spaces/Overview figures",
  component: OverviewWidgetFrame,
  decorators: [
    (Story) => (
      <main style={{ padding: "var(--space-md)", maxInlineSize: "58rem" }}>
        <h1>Overview</h1>
        <Story />
      </main>
    ),
  ],
  args: {
    frame: { size: "L", headingLevel: 2 },
    phone: false,
    navigation,
    widget: waitingFigure(fourteenDays),
  },
} satisfies Meta<typeof OverviewWidgetFrame>;
export default meta;
type Story = StoryObj<typeof meta>;
const phone = {
  args: { frame: { size: "phone", headingLevel: 2 }, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
} satisfies Partial<Story>;

export const NoRequests: Story = { args: { widget: waitingFigure([]) } };
export const NoRequestsPhone: Story = {
  ...phone,
  args: { ...phone.args, widget: waitingFigure([]) },
};
export const OneRequest: Story = {
  args: { widget: waitingFigure([3 * day + 60]) },
};
export const OneRequestPhone: Story = {
  ...phone,
  args: { ...phone.args, widget: waitingFigure([3 * day + 60]) },
};
export const FourteenDays: Story = {};
export const FourteenDaysPhone: Story = phone;
export const PastFourteenDays: Story = {
  args: {
    widget: waitingFigure([...fourteenDays.slice(6), 16 * day, 21 * day]),
  },
};
export const OnlyPastFourteenDays: Story = {
  args: { widget: waitingFigure([16 * day, 21 * day]) },
};
export const LargeHealthCounts: Story = {
  args: {
    frame: { size: "M", headingLevel: 2 },
    widget: goalsFigure(largeCounts),
  },
};
export const LargeHealthCountsSmall: Story = {
  args: {
    frame: { size: "S", headingLevel: 2 },
    widget: goalsFigure(largeCounts),
  },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "18rem" }}>
        <Story />
      </div>
    ),
  ],
};
export const LargeHealthCountsPhone: Story = {
  ...phone,
  args: { ...phone.args, widget: goalsFigure(largeCounts) },
};
export const OneGoal: Story = {
  args: {
    frame: { size: "M", headingLevel: 2 },
    widget: goalsFigure({ on: 1 }),
  },
};
