import type { Meta, StoryObj } from "@storybook/react-vite";
import { RecordExample } from "../../patterns/page-header/page-header.examples";
import { Tile } from "../../primitives/tile";
import { HarnessLogo } from "../agents/harness-logo";
import { StatusLabel } from "../shared/status-label";
import { agent, person, space, world } from "../story-data/world";

const task = world.tasks.find(
  (entry) => entry.key === "T-41" && entry.state === "Working",
);
const taskAgent = task && agent(task.agent);
const sponsor = taskAgent && person(taskAgent.sponsor);
const taskSpace = task && space(task.space);
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

if (!task || !taskAgent || !sponsor || !taskSpace) {
  throw new Error(
    "The page header needs a sample task, its agent, sponsor and space.",
  );
}

const meta = {
  title: "Product/Compositions/PageHeader",
  component: RecordExample,
  parameters: { layout: "fullscreen" },
  args: {
    task,
    status: <StatusLabel object="task" state="working" />,
    metadataLeading: (
      <Tile
        letter={taskAgent.name.charAt(0)}
        tone={tones[taskAgent.tint]}
        size="sm"
      />
    ),
    metadata: (
      <>
        {taskAgent.name}{" "}
        <HarnessLogo harness={taskAgent.harness} namedBy={taskAgent.name} /> for{" "}
        {sponsor.name.split(" ")[0]} · {taskSpace.name} · updated {task.age} ago
      </>
    ),
  },
} satisfies Meta<typeof RecordExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Record: Story = {};
export const WorstCase: Story = { args: { state: "worst" } };
export const Viewer: Story = { args: { state: "viewer" } };
export const Loading: Story = { args: { state: "loading" } };
export const Menu: Story = { args: { open: "popover" } };
export const MenuOnPhone: Story = {
  args: { open: "sheet" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
