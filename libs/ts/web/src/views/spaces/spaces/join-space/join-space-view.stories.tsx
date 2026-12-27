import type { Meta, StoryObj } from "@storybook/react-vite";

import { JoinSpaceStory } from "../../../../sample/join-space-story";

const meta = {
  title: "Spaces/Spaces/Join a space",
  component: JoinSpaceStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof JoinSpaceStory>;
export default meta;
type Story = StoryObj<typeof meta>;

const onPhone = { viewport: { value: "phone", isRotated: false } };

export const Default: Story = { name: "Join a space" };

export const DefaultPhone: Story = {
  name: "Join a space on a phone",
  args: { phone: true },
  globals: onPhone,
};

export const Linked: Story = {
  name: "A link into the space",
  args: { state: "linked" },
};

export const LinkedPhone: Story = {
  name: "A link into the space on a phone",
  args: { state: "linked", phone: true },
  globals: onPhone,
};

export const RequestLink: Story = {
  name: "A request link",
  args: { state: "request-link" },
};

export const RequestLinkPhone: Story = {
  name: "A request link on a phone",
  args: { state: "request-link", phone: true },
  globals: onPhone,
};

export const Joining: Story = { name: "Joining", args: { state: "joining" } };

export const JoiningPhone: Story = {
  name: "Joining on a phone",
  args: { state: "joining", phone: true },
  globals: onPhone,
};

export const Unknown: Story = {
  name: "Result unknown",
  args: { state: "unknown" },
};

export const UnknownPhone: Story = {
  name: "Result unknown on a phone",
  args: { state: "unknown", phone: true },
  globals: onPhone,
};

export const Refused: Story = { name: "Refused", args: { state: "refused" } };

export const RefusedPhone: Story = {
  name: "Refused on a phone",
  args: { state: "refused", phone: true },
  globals: onPhone,
};

export const LongName: Story = {
  name: "Long name",
  args: { state: "long-name" },
};

export const LongNamePhone: Story = {
  name: "Long name on a phone",
  args: { state: "long-name", phone: true },
  globals: onPhone,
};

export const NoAbout: Story = { name: "No About", args: { state: "no-about" } };

export const NoAboutPhone: Story = {
  name: "No About on a phone",
  args: { state: "no-about", phone: true },
  globals: onPhone,
};

export const NoAgents: Story = {
  name: "No agents",
  args: { state: "no-agents" },
};

export const NoAgentsPhone: Story = {
  name: "No agents on a phone",
  args: { state: "no-agents", phone: true },
  globals: onPhone,
};
