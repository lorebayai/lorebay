import type { Meta, StoryObj } from "@storybook/react-vite";
import { InvalidAuthLink } from "../pages/auth-confirm-client";
import { endedSetupLink, SetupLinkRefused } from "../pages/new-password-client";

const meta = {
  title: "Account/Accounts/Sign up/Invalid and ended links",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

export const InvalidConfirmationLink: Story = {
  name: "Invalid confirmation link",
  render: () => <InvalidAuthLink />,
};

export const EndedSetupLink: Story = {
  name: "Setup link ended",
  render: () => <SetupLinkRefused state="ended" sentence={endedSetupLink} />,
};
