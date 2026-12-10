import type { Meta, StoryObj } from "@storybook/react-vite";
import { Hand, Target } from "lucide-react";
import { everySurface } from "../../../../sample/frame";
import { spaceActor } from "../../../../sample/spaces-shared";
import { ageText } from "../../requests/request";
import { OverviewWidgetFrame, type OverviewWidget } from "./overview-widgets";

const navigation = { namespace: "rowanfield", released: everySurface };
const day = 24 * 60;
const agents = ["Quill", "Harbor", "Lark"] as const;
const asks = [
  "Which user limit goes in the launch FAQ?",
  "Send the launch email to Starter customers?",
  "Is the plan table ready to publish?",
];

function waiting(ages: readonly number[]): OverviewWidget {
  return {
    title: "Waiting on people",
    icon: Hand,
    empty: ages.length === 0,
    content: {
      type: "waiting",
      reader: "Elena Ortiz",
      ownCount: 0,
      waitCount: ages.length,
      verbCounts: [{ label: "to answer", count: ages.length }],
      blockingCount: 0,
      oldestWait: ages.length ? ageText(Math.max(...ages)) : undefined,
      others: ages.map((minutes, index) => ({
        id: String(index),
        preview: false,
        agent: agents[index % agents.length] ?? agents[0],
        q: asks[index % asks.length] ?? "",
        who: index % 2 ? "Miles Carter" : "Priya Nair",
        age: ageText(minutes),
        minutes,
      })),
      actors: Object.fromEntries(
        agents.map((name) => [name, spaceActor(name)]),
      ),
      shortcuts: false,
      hasReceipt: false,
    },
  };
}

const worst = [
  { key: "G-1", name: "Crew launch", state: "off", owner: "Elena Ortiz" },
  {
    key: "G-2",
    name: "Help center move",
    state: "blocked",
    owner: "Miles Carter",
  },
  {
    key: "G-4",
    name: "Crew launch webinar",
    state: "risk",
    owner: "Priya Nair",
  },
];

function goals(counts: Readonly<Record<string, number>>): OverviewWidget {
  return {
    title: "Goals",
    icon: Target,
    empty: false,
    content: {
      type: "goals",
      day: "2026-11-25",
      spaces: [{ id: "crew", name: "Crew launch", href: "/rowanfield/crew" }],
      goals: Object.entries(counts).flatMap(([state, count]) =>
        Array.from({ length: count }, (_, index) => {
          const named =
            index === 0 && worst.find((goal) => goal.state === state);
          return {
            key: named ? named.key : `${state}-${String(index)}`,
            name: named ? named.name : `Launch region ${String(index + 1)}`,
            space: "crew",
            state,
            owner: named ? named.owner : "Elena Ortiz",
            passed: 1,
            total: 3,
          };
        }),
      ),
    },
  };
}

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
    widget: waiting(fourteenDays),
  },
} satisfies Meta<typeof OverviewWidgetFrame>;
export default meta;
type Story = StoryObj<typeof meta>;
const phone = {
  args: { frame: { size: "phone", headingLevel: 2 }, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
} satisfies Partial<Story>;

export const NoRequests: Story = { args: { widget: waiting([]) } };
export const NoRequestsPhone: Story = {
  ...phone,
  args: { ...phone.args, widget: waiting([]) },
};
export const OneRequest: Story = {
  args: { widget: waiting([3 * day + 60]) },
};
export const OneRequestPhone: Story = {
  ...phone,
  args: { ...phone.args, widget: waiting([3 * day + 60]) },
};
export const FourteenDays: Story = {};
export const FourteenDaysPhone: Story = phone;
export const PastFourteenDays: Story = {
  args: {
    widget: waiting([...fourteenDays.slice(6), 16 * day, 21 * day]),
  },
};
export const OnlyPastFourteenDays: Story = {
  args: { widget: waiting([16 * day, 21 * day]) },
};
export const LargeHealthCounts: Story = {
  args: {
    frame: { size: "M", headingLevel: 2 },
    widget: goals(largeCounts),
  },
};
export const LargeHealthCountsSmall: Story = {
  args: {
    frame: { size: "S", headingLevel: 2 },
    widget: goals(largeCounts),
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
  args: { ...phone.args, widget: goals(largeCounts) },
};
export const OneGoal: Story = {
  args: { frame: { size: "M", headingLevel: 2 }, widget: goals({ on: 1 }) },
};
