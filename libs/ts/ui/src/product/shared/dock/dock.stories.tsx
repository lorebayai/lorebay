import type { Meta, StoryObj } from "@storybook/react-vite";
import { UserRoundPlus } from "lucide-react";
import { within } from "storybook/test";
import { Button } from "../../../primitives/button";
import { Dock } from "./dock";
import {
  enlargedFrame,
  phoneViewport,
  sharedFrame,
  WaitingExample,
} from "../shared-parts.story-harness";

const meta = {
  title: "Product/Shared/Dock",
  component: WaitingExample,
  decorators: [sharedFrame],
  globals: phoneViewport,
  args: { phone: true, object: "goal" },
} satisfies Meta<typeof WaitingExample>;
export default meta;

type Story = StoryObj<typeof meta>;

export const Goal: Story = { args: { object: "goal", multiple: true } };
export const Task: Story = { args: { object: "task" } };
export const Answered: Story = { args: { object: "task", settled: true } };
export const CopyPrompt: Story = { args: { object: "task", copy: true } };
export const CopyPromptFailed: Story = {
  args: { object: "task", copy: true },
  beforeEach: () => {
    const saved = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: () => Promise.reject(new Error("Clipboard denied")),
      },
    });
    return () => {
      if (saved) Object.defineProperty(navigator, "clipboard", saved);
      else Reflect.deleteProperty(navigator, "clipboard");
    };
  },
  play: async ({ canvasElement, userEvent }) => {
    const dock = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await dock.findByRole("button", { name: /^Copy a prompt for/u }),
    );
  },
};
export const Library: Story = { args: { object: "library" } };
export const Handoff: Story = { args: { object: "goal", handoff: true } };
export const Direct: Story = { args: { object: "goal", direct: true } };
export const Receipt: Story = {
  args: { object: "goal", initiallyAnswered: true },
};
export const Empty: Story = { args: { object: "goal", initiallyEmpty: true } };
export const WorstCase: Story = {
  decorators: [enlargedFrame],
  args: { object: "library", worst: true },
};

export const Workspace: Story = {
  render: () => (
    <Dock variant="workspace" label="People" summary="2 setup links open">
      <Button variant="primary" size="touch" leadingIcon={UserRoundPlus}>
        Add people
      </Button>
    </Dock>
  ),
};

export const WorkspaceActionOnly: Story = {
  render: () => (
    <Dock variant="workspace" label="People">
      <Button variant="primary" size="touch" leadingIcon={UserRoundPlus}>
        Add people
      </Button>
    </Dock>
  ),
};
