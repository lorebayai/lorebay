import type { Meta, StoryObj } from "@storybook/react-vite";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import type { TaskStripTask } from "../../tasks/task-strip";
import {
  SpanStrip,
  type SpanStripEndedPeriod,
  type SpanStripPeriod,
} from "./span-strip";
import styles from "./span-strip-stories.module.css";

const goalName = "Crew launch";

function task(
  taskKey: string,
  state: TaskStripTask["state"],
  who?: string,
): TaskStripTask {
  const record = world.tasks.find(({ key }) => key === taskKey);
  if (!record)
    throw new Error(
      "A period needs its shared task record to describe the work.",
    );

  return { taskKey, title: record.title, now: record.now, state, who };
}

const noChecks = { passed: 0, total: 4 };
const oneCheck = { passed: 1, total: 4 };

const periods: readonly SpanStripPeriod[] = [
  {
    id: "nov-2",
    range: "Nov 2–8",
    headline: "Collected the partner list",
    tasksEnded: 3,
    checks: noChecks,
    spend: { amount: "$60" },
  },
  {
    id: "nov-9",
    range: "Nov 9–15",
    headline: "List signed off; kit drafted",
    tasksEnded: 4,
    checks: oneCheck,
    spend: { amount: "$75" },
  },
  {
    id: "nov-16",
    range: "since Nov 16",
    headline: "Fixing the Crew launch preview",
    live: true,
    tasks: [
      task("T-29", "failed"),
      task("T-47", "working"),
      task("T-48", "waiting", "Miles Carter"),
    ],
    checks: oneCheck,
    spend: { amount: "$50", note: "so far" },
  },
];

const earlier: readonly SpanStripEndedPeriod[] = [
  {
    id: "sep-21",
    range: "Sep 21–27",
    headline: "Listed the partners",
    tasksEnded: 2,
    checks: noChecks,
    spend: { amount: "$20" },
  },
  {
    id: "sep-28",
    range: "Sep 28–Oct 4",
    headline: "Drafted the outreach",
    tasksEnded: 3,
    checks: noChecks,
    spend: { amount: "$25" },
  },
  {
    id: "oct-5",
    range: "Oct 5–11",
    headline: "Sent the first partner messages",
    tasksEnded: 5,
    checks: noChecks,
    spend: { amount: "$30" },
  },
  {
    id: "oct-12",
    range: "Oct 12–18",
    headline: "Chased the replies",
    tasksEnded: 2,
    checks: noChecks,
    spend: { amount: "$25" },
    failed: 1,
  },
  {
    id: "oct-19",
    range: "Oct 19–25",
    headline: "Collected the replies",
    tasksEnded: 4,
    checks: noChecks,
    spend: { amount: "$30" },
  },
  {
    id: "oct-26",
    range: "Oct 26–Nov 1",
    headline: "Cleaned the list",
    tasksEnded: 3,
    checks: noChecks,
    spend: { amount: "$35" },
  },
];

const nine = [...earlier, ...periods];

const meta = {
  title: "Product/Goals/SpanStrip",
  component: SpanStrip,
  args: { goalName, periods, title: `${goalName}, run` },
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story, { parameters }) =>
      parameters.phoneShell ? (
        <Story />
      ) : (
        <main className={styles.stage}>
          <Story />
        </main>
      ),
  ],
} satisfies Meta<typeof SpanStrip>;

export default meta;
type Story = StoryObj<typeof meta>;

export const DatedCells: Story = {};

export const NinePeriods: Story = {
  args: { title: "Demo copy, nine periods", periods: nine, compactCount: 7 },
};

const live = {
  title: "Goal page head",
  variant: "live",
  periods: nine,
  summary: "Nine periods since Sep 21 · demo copy",
  firstDate: "Sep 21",
} as const;

export const LiveNow: Story = { args: live };

export const LiveNowCollapsed: Story = {
  args: { ...live, defaultTasksOpen: false },
};

export const Phone: Story = {
  args: { title: "Run", variant: "phone" },
  parameters: { phoneShell: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <PhoneStoryShell
      space="research"
      section="Goals"
      tab="Spaces"
      inbox={3}
      push={{ back: "Goals", title: goalName }}
    >
      <SpanStrip {...args} />
    </PhoneStoryShell>
  ),
};
