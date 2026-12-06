import type { Meta, StoryObj } from "@storybook/react-vite";
import { PeopleAgentsStory } from "../../../../sample/people-agents-story";
import { SpaceOverviewStory } from "../../../../sample/space-overview-story";

const meta = {
  title: "Spaces/Tasks/Widgets",
  component: SpaceOverviewStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SpaceOverviewStory>;
export default meta;
type Story = StoryObj<typeof meta>;

const phone = { viewport: { value: "phone", isRotated: false } };

export const AtWork: Story = {
  name: "At work now",
  args: { state: "balanced" },
};
export const AtWorkPhone: Story = {
  name: "At work now on a phone",
  args: { state: "balanced", phone: true },
  globals: phone,
};
export const FirstJoin: Story = {
  name: "First join",
  args: { state: "setup-agent-joined" },
};
export const FirstJoinPhone: Story = {
  name: "First join on a phone",
  args: { state: "setup-agent-joined", phone: true },
  globals: phone,
};
export const NoAgents: Story = {
  name: "No agents joined",
  args: { state: "new-space" },
};
export const NoAgentsPhone: Story = {
  name: "No agents joined on a phone",
  args: { state: "phone-new-space", phone: true },
  globals: phone,
};
export const Idle: Story = {
  name: "Idle after 24 hours",
  args: { state: "setup-agent-idle" },
};
export const IdlePhone: Story = {
  name: "Idle after 24 hours on a phone",
  args: { state: "setup-agent-idle", phone: true },
  globals: phone,
};
export const YourAgents: Story = {
  name: "Returned and failed, your agents",
  render: () => <PeopleAgentsStory mode="default" />,
};
export const InSpace: Story = {
  name: "Returned and failed, a space",
  args: { state: "all-widgets" },
};
export const InSpacePhone: Story = {
  name: "Returned and failed, a space on a phone",
  args: { state: "all-widgets", phone: true },
  globals: phone,
};
