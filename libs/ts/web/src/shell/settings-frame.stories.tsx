import type { Meta, StoryObj } from "@storybook/react-vite";
import { ProfileStory } from "../sample/me-page";

const meta = {
  title: "Shell/Settings",
  component: ProfileStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof ProfileStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Profile: Story = {
  args: {
    initial: "default",
    settingsNavItems: [
      {
        id: "settingsNavItems",
        label: "‹settingsNavItems›",
        href: "#settingsNavItems",
      },
    ],
  },
};

export const MeOnAPhone: Story = {
  name: "Me on a phone",
  args: { initial: "me-index" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
