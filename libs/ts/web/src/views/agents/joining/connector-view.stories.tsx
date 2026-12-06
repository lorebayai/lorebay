import { expect } from "storybook/test";
import { refuseClipboard } from "../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { connectorFixture } from "../../../sample/ways-in";
import {
  ConnectorStory,
  type ConnectorStoryState,
} from "../../../sample/ways-in-joining-story";

const meta = {
  title: "Agents/Join prompt/Connector instructions",
  component: ConnectorStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof ConnectorStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(state: ConnectorStoryState, phone = false): Story {
  return {
    args: { state },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Default = {
  ...story("default"),
  name: "Connector instructions for a workspace admin",
};
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Two pictures, two values on a phone",
};

export const Copied: Story = { ...story("copied"), name: "Address copied" };
export const CopiedPhone: Story = {
  ...story("copied", true),
  name: "Address copied on a phone",
};

export const Narrow: Story = { ...story("narrow"), name: "Narrow" };
export const NarrowPhone: Story = {
  ...story("narrow", true),
  name: "Narrow on a phone",
};

export const NoAddress: Story = {
  ...story("no-address"),
  name: "Malformed query",
};
export const NoAddressPhone: Story = {
  ...story("no-address", true),
  name: "Malformed query on a phone",
};

export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};

export const Short: Story = { ...story("short"), name: "Short values" };
export const ShortPhone: Story = {
  ...story("short", true),
  name: "Short values on a phone",
};

export const WorstCase: Story = { ...story("worst-case"), name: "WorstCase" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "WorstCase on a phone",
};

export const ConnectorNameCopyRefused: Story = {
  ...Default,
  name: "Connector name copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Copy the name" }),
    );
    await expect(
      await canvas.findByRole("button", { name: "Select and copy" }),
    ).toBeVisible();
    await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
      connectorFixture.name,
    );
  },
};

export const ConnectorAddressCopyRefused: Story = {
  ...Default,
  name: "Connector address copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Copy the address" }),
    );
    await expect(
      await canvas.findByRole("button", { name: "Select and copy" }),
    ).toBeVisible();
    await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
      connectorFixture.address,
    );
  },
};
