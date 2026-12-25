import { expect, waitFor, within } from "storybook/test";
import { moss, stopPrompt } from "../../../sample/people";
import { refuseClipboard } from "../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { PeopleAgentsStory } from "../../../sample/people-agents-story";

const meta = {
  title: "Agents/Disconnect",
  component: PeopleAgentsStory,
  parameters: { layout: "fullscreen" },
  args: { mode: "default" },
} satisfies Meta<typeof PeopleAgentsStory>;
export default meta;

type Story = StoryObj<typeof meta>;

function story(mode: string, phone = false): Story {
  return {
    args: { mode, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const DisconnectAnAgent: Story = {
  ...story("disconnect-one"),
  name: "Disconnect an agent",
};

export const DisconnectAnAgentPhone: Story = {
  ...story("disconnect-one", true),
  name: "Disconnect an agent on a phone",
};

export const RemoveFromASpace: Story = {
  ...story("disconnect-space"),
  name: "Remove from a space",
};

export const RemoveFromASpacePhone: Story = {
  ...story("disconnect-space", true),
  name: "Remove from a space on a phone",
};

export const DisconnectASignIn: Story = {
  ...story("disconnect-sign-in"),
  name: "Disconnect a sign-in",
};

export const DisconnectASignInPhone: Story = {
  ...story("disconnect-sign-in", true),
  name: "Disconnect a sign-in on a phone",
};

export const DisconnectASharedTool: Story = {
  ...story("disconnect-shared"),
  name: "Disconnect a shared tool",
};

export const DisconnectASharedToolPhone: Story = {
  ...story("disconnect-shared", true),
  name: "Disconnect a shared tool on a phone",
};

export const DisconnectAll: Story = {
  ...story("disconnect-all"),
  name: "Disconnect all",
};

export const DisconnectAllPhone: Story = {
  ...story("disconnect-all", true),
  name: "Disconnect all on a phone",
};

export const DisconnectPrivateGoal: Story = {
  ...story("disconnect-private-goal"),
  name: "Disconnect with a goal in a private space",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const heading = await page.findByText("What stops", { exact: true });
    const goal = await page.findByText(
      "1 goal in a private space loses its agent.",
    );
    await waitFor(async () => {
      await expect(heading).toBeVisible();
      await expect(goal).toBeVisible();
    });
  },
};

export const DisconnectPrivateGoalPhone: Story = {
  ...story("disconnect-private-goal", true),
  name: "Disconnect with a goal in a private space on a phone",
};

export const StopPromptCopyRefused: Story = {
  ...DisconnectAnAgent,
  name: "Disconnect stop prompt copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const copy = await page.findByRole("button", {
      name: "Copy a stop prompt",
    });
    await waitFor(async () => {
      await expect(copy).toBeVisible();
    });
    await userEvent.click(copy);
    await expect(
      await page.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(stopPrompt(moss));
  },
};
