import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { action } from "storybook/actions";
import { sampleBases } from "../../../../sample/ways-in";
import { UsernameView } from "./username-view";

const meta = {
  title: "Account/Accounts/Sign in/Username",
  component: UsernameView,
  parameters: { layout: "fullscreen" },
  args: {
    suggestion: `${world.me.personal}-ortiz`,
    webBase: sampleBases.web,
    busy: false,
    offline: false,
    onSubmit: action("Continue with username"),
  },
} satisfies Meta<typeof UsernameView>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Username: Story = {};

export const UsernamePhone: Story = {
  name: "Username on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const UsernameTaken: Story = {
  name: "Username taken",
  args: {
    refusal: {
      sentence: "This username is taken.",
      suggestion: `${world.me.personal}-ortiz-2`,
    },
  },
};
