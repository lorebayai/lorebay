import type { Meta, StoryObj } from "@storybook/react-vite";
import { type WaysInState } from "../../../../sample/ways-in";
import { renderWaysInHandoff } from "../../../../sample/ways-in-handoff";
import { WaysInStory } from "../../../../sample/ways-in-story";

const meta = {
  title: "Account/Accounts/Forgot password",
  component: WaysInStory,
  parameters: { layout: "fullscreen" },
  args: {
    state: "forgot-password:default",
    renderHandoff: renderWaysInHandoff,
  },
} satisfies Meta<typeof WaysInStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(
  state: Extract<WaysInState, `forgot-password:${string}`>,
  phone = false,
): Story {
  return {
    args: { state },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Default: Story = {
  ...story("forgot-password:default"),
  name: "Forgot password",
};
export const DefaultPhone: Story = {
  ...story("forgot-password:default", true),
  name: "Forgot password on a phone",
};

export const Errors: Story = {
  ...story("forgot-password:errors"),
  name: "Error at the field",
};
export const ErrorsPhone: Story = {
  ...story("forgot-password:errors", true),
  name: "Error at the field on a phone",
};

export const Sent: Story = {
  ...story("forgot-password:sent"),
  name: "Recovery email sent",
};
export const SentPhone: Story = {
  ...story("forgot-password:sent", true),
  name: "Recovery email sent on a phone",
};

export const GoogleOnly: Story = {
  ...story("forgot-password:google-only"),
  name: "Google only (reads the same)",
};
export const GoogleOnlyPhone: Story = {
  ...story("forgot-password:google-only", true),
  name: "Google only (reads the same) on a phone",
};

export const Unknown: Story = {
  ...story("forgot-password:unknown"),
  name: "Unknown address (reads the same)",
};
export const UnknownPhone: Story = {
  ...story("forgot-password:unknown", true),
  name: "Unknown address (reads the same) on a phone",
};

export const Slow: Story = { ...story("forgot-password:slow"), name: "Slow" };
export const SlowPhone: Story = {
  ...story("forgot-password:slow", true),
  name: "Slow on a phone",
};

export const Offline: Story = {
  ...story("forgot-password:offline"),
  name: "Offline",
};
export const OfflinePhone: Story = {
  ...story("forgot-password:offline", true),
  name: "Offline on a phone",
};

export const Loading: Story = {
  ...story("forgot-password:loading"),
  name: "Loading",
};
export const LoadingPhone: Story = {
  ...story("forgot-password:loading", true),
  name: "Loading on a phone",
};

export const WorstCase: Story = {
  ...story("forgot-password:worst-case"),
  name: "WorstCase",
};
export const WorstCasePhone: Story = {
  ...story("forgot-password:worst-case", true),
  name: "WorstCase on a phone",
};
