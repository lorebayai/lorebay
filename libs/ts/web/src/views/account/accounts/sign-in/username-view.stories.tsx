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
    onSubmit: action("Confirm username"),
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
      sentence: `lorebay.example.com/${world.me.personal}-ortiz is taken. Try lorebay.example.com/${world.me.personal}-ortiz-2.`,
      suggestion: `${world.me.personal}-ortiz-2`,
    },
  },
};
export const UsernameTakenPhone: Story = {
  ...UsernameTaken,
  name: "Username taken on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const UsernameEmpty: Story = {
  name: "No username to suggest",
  args: { suggestion: "" },
};

export const UsernameBusy: Story = {
  name: "Saving the username",
  args: { busy: true },
};
export const UsernameLong: Story = {
  name: "Long server address on a phone",
  args: {
    suggestion: "maximiliana-featherstonehaugh-cholmondeley-of-rowanfield-2",
    webBase: "https://lorebay.regional-research.rowanfield.example.com",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
