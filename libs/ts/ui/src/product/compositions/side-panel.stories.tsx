import { longPanelTask, panelTaskRows } from "../story-data/task-list-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { PanelExample } from "../../patterns/side-panel/side-panel.examples";
import { HarnessLogo } from "../agents/harness-logo";
import { GoalStatus } from "../goals/goal-status";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { agent, goalChecks, space, world } from "../story-data/world";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const [sideTask, ...otherTasks] = panelTaskRows;
if (!sideTask) throw new Error("The side panel needs a sample task to open.");

const meta = {
  title: "Product/Compositions/SidePanel",
  component: PanelExample,
  parameters: { layout: "fullscreen" },
  args: {
    source: [sideTask, ...otherTasks],
    parts: {
      status: ({ state, age, waitingOn }, inList) =>
        state === "Returned" ? (
          <StatusLabel object="review" state="returned" />
        ) : (
          <StatusLabel
            object="task"
            state={state.toLowerCase() as Lowercase<typeof state>}
            who={waitingOn}
            viewer={world.me.name}
            since={inList ? age : undefined}
          />
        ),
      rowAgent: (name) => {
        const entry = agent(name);
        return (
          <AgentMark
            name={name}
            harness={entry?.harness}
            tone={entry && tones[entry.tint]}
            nested
          />
        );
      },
      harness: (name) => <HarnessLogo harness={agent(name)?.harness} />,
      goals: (
        <div>
          {world.goals.slice(0, 3).map((goal) => (
            <GoalStatus
              key={goal.space + goal.key}
              goal={{
                name: goal.name,
                space: space(goal.space)?.name,
                due: goal.due,
                state: goal.state,
                checks: goalChecks(goal),
              }}
            />
          ))}
        </div>
      ),
    },
  },
} satisfies Meta<typeof PanelExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Push: Story = {};
export const WorstCase: Story = {
  args: { initial: "worst", source: [longPanelTask] },
};
export const Overlay: Story = { args: { variant: "overlay" } };
export const PhoneList: Story = {
  args: { initial: "back" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const PhoneDetail: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};
