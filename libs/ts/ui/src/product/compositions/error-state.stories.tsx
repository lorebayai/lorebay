import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileSpreadsheet, FileText } from "lucide-react";
import { WidgetExample } from "../../patterns/error-state/error-state.examples";
import { FileTile } from "../files/file-tile";
import { GoalStatus } from "../goals/goal-status";
import { agent, goalChecks, person, space, world } from "../story-data/world";

const goals = world.goals.slice(0, 2).map((goal) => (
  <GoalStatus
    key={goal.name}
    goal={{
      name: goal.name,
      due: goal.due,
      state: goal.state,
      space: space(goal.space)?.name,
      checks: goalChecks(goal),
    }}
  />
));

const files = world.files.slice(0, 2).map(({ name, size, age, by, kind }) => {
  const creator = person(by);
  const worker = agent(by);
  return (
    <FileTile
      key={name}
      href="#file"
      variant="row"
      name={name}
      kind={kind}
      preview={{
        kind: "kind",
        icon: kind === "PDF" ? FileText : FileSpreadsheet,
        extension: kind === "PDF" ? "PDF" : "XLSX",
        size,
      }}
      size={size}
      age={age}
      author={
        creator
          ? { kind: "person", name: creator.name }
          : worker
            ? { kind: "agent", name: worker.name }
            : undefined
      }
    />
  );
});

const meta = {
  title: "Product/Compositions/ErrorState",
  component: WidgetExample,
  args: { goals, files },
} satisfies Meta<typeof WidgetExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const WidgetFailed: Story = {};
export const WidgetFailedAgain: Story = { args: { initialState: "again" } };
export const WidgetLoading: Story = { args: { initialState: "loading" } };
export const WidgetLoaded: Story = { args: { initialState: "loaded" } };
