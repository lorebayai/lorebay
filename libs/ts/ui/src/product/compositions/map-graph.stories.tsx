import type { Meta, StoryObj } from "@storybook/react-vite";
import { MapGraph } from "../../patterns/map-graph";
import {
  MapGraphExample,
  mapGraphStoryProps,
  storyMaps,
  waitingName,
  type StoryTask,
} from "../../patterns/map-graph/map-graph-story";
import { Tile, type TileProps } from "../../primitives/tile";
import { CheckPip } from "../goals/check-pips";
import { GoalStatus } from "../goals/goal-status";
import { StatusLabel, type StatusState } from "../shared/status-label";
import { agent, goalChecks, space, world } from "../story-data/world";

const tones = ["tint-1", "tint-2", "tint-3"] satisfies TileProps["tone"][];

const slots: NonNullable<Parameters<typeof mapGraphStoryProps>[3]> = {
  root: (goal) => (
    <GoalStatus
      goal={{
        name: goal.name,
        space: goal.space,
        due: goal.due,
        state: goal.state,
        checks: goalChecks(goal),
      }}
    />
  ),
  check: (state) => <CheckPip state={state} aria-hidden="true" />,
  mark: (task) => {
    const tint = agent(task.agent)?.tint ?? 1;
    return (
      <Tile letter={task.agent.slice(0, 1)} tone={tones[tint - 1]} size="sm" />
    );
  },
  status: (task) => {
    const name = waitingName(task);
    const who = world.people.find(
      (person) => person.name.split(" ")[0] === name,
    )?.name;
    return (
      <StatusLabel
        object="task"
        state={task.state.toLowerCase() as StatusState<"task">}
        who={who}
      />
    );
  },
  firstCheckName: (name) =>
    name === world.me.name ? "you" : name?.split(" ")[0],
};

const launch = world.goals.find(({ key }) => key === "G-1");
const sharedGoal =
  launch?.state === "off"
    ? { ...launch, space: space(launch.space)?.name ?? launch.space }
    : undefined;

const sharedTasks: StoryTask[] = storyMaps.partner.tasks.map((task) => {
  const record = world.tasks.find(({ key }) => key === task.key);
  if (!record || record.state === "Quiet") return task;
  return { ...task, ...record, now: task.now };
});

const meta = {
  title: "Product/Compositions/MapGraph",
  component: MapGraph,
  parameters: { docs: { source: { type: "code" } } },
} satisfies Meta<typeof MapGraph>;

export default meta;
type Story = StoryObj<typeof meta>;

function example(
  name: keyof typeof storyMaps,
  variant: "graph" | "outline",
  phone = false,
): Story {
  const { title, goal, tasks } = storyMaps[name];
  const args = mapGraphStoryProps(
    name === "partner" ? (sharedGoal ?? goal) : goal,
    name === "partner" ? sharedTasks : tasks,
    variant,
    slots,
  );
  return {
    args,
    render: (props) => (
      <MapGraphExample title={title} props={props} phone={phone} />
    ),
  };
}

export const Graph = example("partner", "graph");
export const WorstCase = example("finance", "graph");
export const Outline = example("partner", "outline");
export const NoChecksYet = example("holiday", "outline");
export const OutlineWorstCase = example("finance", "outline");
export const Phone: Story = {
  ...example("partner", "outline", true),
  globals: { viewport: { value: "phone", isRotated: false } },
};
