import { sampleTaskRows } from "../story-data/task-list-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { NamedExample } from "../../patterns/sort-control/sort-control.examples";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { agent, person, world } from "../story-data/world";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const meta = {
  title: "Product/Compositions/SortControl",
  component: NamedExample,
  parameters: { layout: "fullscreen" },
  args: {
    source: sampleTaskRows.map((task) => ({ ...task, detail: task.now })),
    renderStatus: ({ state, age }) =>
      state === "Returned" ? (
        <StatusLabel object="review" state="returned" />
      ) : (
        <StatusLabel
          object="task"
          state={
            state.toLowerCase() as Lowercase<Exclude<typeof state, "Returned">>
          }
          who={state === "Waiting" ? person("miles")?.name : undefined}
          viewer={world.me.name}
          since={age}
        />
      ),
    renderAgent: ({ agent: name }) => {
      const details = agent(name);
      return <AgentMark name={name} tone={details && tones[details.tint]} />;
    },
  },
} satisfies Meta<typeof NamedExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const NamedOrders: Story = {};
export const NamedMenu: Story = { args: { defaultOpen: true } };
export const Phone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const OpenOnPhone: Story = {
  args: { phone: true, defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
