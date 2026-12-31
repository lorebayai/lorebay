import type { Meta, StoryObj } from "@storybook/react-vite";
import { type WaysInState } from "../../../../sample/ways-in";
import { renderWaysInHandoff } from "../../../../sample/ways-in-handoff";
import { WaysInStory } from "../../../../sample/ways-in-story";

const meta = {
  title: "Account/Accounts/New password",
  component: WaysInStory,
  parameters: { layout: "fullscreen" },
  args: { state: "new-password:default", renderHandoff: renderWaysInHandoff },
} satisfies Meta<typeof WaysInStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(
  state: Extract<WaysInState, `new-password:${string}`>,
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
  ...story("new-password:default"),
  name: "Set a new password",
};
export const DefaultPhone: Story = {
  ...story("new-password:default", true),
  name: "Set a new password on a phone",
};

export const ForAccount: Story = {
  ...story("new-password:for-account"),
  name: "Set a new password for an account",
};
export const ForAccountPhone: Story = {
  ...story("new-password:for-account", true),
  name: "Set a new password for an account on a phone",
};

export const SwitchAccount: Story = {
  ...story("new-password:switch-account"),
  name: "Set a new password switching account",
};
export const SwitchAccountPhone: Story = {
  ...story("new-password:switch-account", true),
  name: "Set a new password switching account on a phone",
};

export const Confirm: Story = {
  ...story("new-password:confirm"),
  name: "Confirm the recovery link",
};
export const ConfirmPhone: Story = {
  ...story("new-password:confirm", true),
  name: "Confirm the recovery link on a phone",
};

export const ConfirmForAccount: Story = {
  ...story("new-password:confirm-for-account"),
  name: "Confirm the recovery link for an account",
};
export const ConfirmForAccountPhone: Story = {
  ...story("new-password:confirm-for-account", true),
  name: "Confirm the recovery link for an account on a phone",
};

export const ConfirmSwitchAccount: Story = {
  ...story("new-password:confirm-switch-account"),
  name: "Confirm the recovery link switching account",
};
export const ConfirmSwitchAccountPhone: Story = {
  ...story("new-password:confirm-switch-account", true),
  name: "Confirm the recovery link switching account on a phone",
};

export const Weak: Story = { ...story("new-password:weak"), name: "Too short" };
export const WeakPhone: Story = {
  ...story("new-password:weak", true),
  name: "Too short on a phone",
};

export const Unchanged: Story = {
  ...story("new-password:unchanged"),
  name: "Password unchanged",
};
export const UnchangedPhone: Story = {
  ...story("new-password:unchanged", true),
  name: "Password unchanged on a phone",
};

export const Expired: Story = {
  ...story("new-password:expired"),
  name: "Link expired",
};
export const ExpiredPhone: Story = {
  ...story("new-password:expired", true),
  name: "Link expired on a phone",
};

export const Saved: Story = {
  ...story("new-password:saved"),
  name: "Password saved",
};
export const SavedPhone: Story = {
  ...story("new-password:saved", true),
  name: "Password saved on a phone",
};

export const Slow: Story = { ...story("new-password:slow"), name: "Slow" };
export const SlowPhone: Story = {
  ...story("new-password:slow", true),
  name: "Slow on a phone",
};

export const Offline: Story = {
  ...story("new-password:offline"),
  name: "Offline",
};
export const OfflinePhone: Story = {
  ...story("new-password:offline", true),
  name: "Offline on a phone",
};

export const Loading: Story = {
  ...story("new-password:loading"),
  name: "Loading",
};
export const LoadingPhone: Story = {
  ...story("new-password:loading", true),
  name: "Loading on a phone",
};

export const WorstCase: Story = {
  ...story("new-password:worst-case"),
  name: "WorstCase",
};
export const WorstCasePhone: Story = {
  ...story("new-password:worst-case", true),
  name: "WorstCase on a phone",
};
