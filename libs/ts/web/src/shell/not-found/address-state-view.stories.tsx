import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  AddressStory,
  type AddressState,
} from "../../sample/ways-in-address-story";

const meta = {
  title: "Shell/Not found",
  component: AddressStory,
  parameters: { layout: "fullscreen" },
  args: { state: "unknown" },
} satisfies Meta<typeof AddressStory>;

export default meta;
type Story = StoryObj<typeof meta>;

function story(state: AddressState, phone = false): Story {
  return {
    args: { state },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Unknown: Story = { ...story("unknown"), name: "In the app" };
export const UnknownPhone: Story = {
  ...story("unknown", true),
  name: "In the app on a phone",
};

export const NoAccess: Story = {
  ...story("no-access"),
  name: "No access",
};
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};

export const Outside: Story = { ...story("outside"), name: "Outside the app" };
export const OutsidePhone: Story = {
  ...story("outside", true),
  name: "Outside the app on a phone",
};

export const SignedOut: Story = {
  ...story("signed-out"),
  name: "Signed out",
};
export const SignedOutPhone: Story = {
  ...story("signed-out", true),
  name: "Signed out on a phone",
};

export const TaskShortLink: Story = {
  ...story("task-signed-out"),
  name: "Task short link while signed out",
};
export const TaskShortLinkPhone: Story = {
  ...story("task-signed-out", true),
  name: "Task short link while signed out on a phone",
};

export const Moved: Story = { ...story("moved"), name: "Moved" };
export const MovedPhone: Story = {
  ...story("moved", true),
  name: "Moved on a phone",
};

export const RemovedSpace: Story = {
  ...story("removed-space"),
  name: "Removed from a space",
};
export const RemovedSpacePhone: Story = {
  ...story("removed-space", true),
  name: "Removed from a space on a phone",
};

export const Removed: Story = { ...story("removed"), name: "Removed" };
export const RemovedPhone: Story = {
  ...story("removed", true),
  name: "Removed on a phone",
};

export const Version: Story = {
  ...story("version"),
  name: "Version not kept",
};
export const VersionPhone: Story = {
  ...story("version", true),
  name: "Version not kept on a phone",
};

export const Error: Story = { ...story("error"), name: "Server error" };
export const ErrorPhone: Story = {
  ...story("error", true),
  name: "Server error on a phone",
};

export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};

export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};

export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "WorstCase on a phone",
};
