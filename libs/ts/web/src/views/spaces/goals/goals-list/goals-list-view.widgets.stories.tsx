import type { Meta, StoryObj } from "@storybook/react-vite";
import { HomeStory } from "../../../../sample/home-story";
import { SpaceOverviewStory } from "../../../../sample/space-overview-story";

const meta = {
  title: "Spaces/Goals/Widgets/Goals",
  parameters: { layout: "fullscreen" },
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

export const MyGoals: Story = {
  name: "My goals widget",
  render: () => <HomeStory state="goal-prompt" />,
};

export const SpaceGoals: Story = {
  name: "Goals widget",
  render: () => <SpaceOverviewStory state="balanced" />,
};
