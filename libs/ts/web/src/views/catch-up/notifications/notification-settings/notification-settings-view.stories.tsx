import { expect } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { NotificationSettingsStory } from "../../../../sample/me-page";

const meta = {
  title: "Catch-up/Notifications/Notification settings",
  component: NotificationSettingsStory,
  parameters: { layout: "fullscreen" },
  args: { scenario: "default" },
} satisfies Meta<typeof NotificationSettingsStory>;
export default meta;
type Story = StoryObj<typeof meta>;
type Scenario = Parameters<typeof NotificationSettingsStory>[0]["scenario"];

function story(scenario: Scenario, name: string, phone = false): Story {
  return {
    name,
    args: { scenario },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    render: (args) => (
      <NotificationSettingsStory key={args.scenario} {...args} />
    ),
  };
}
export const Default: Story = {
  ...story("default", "Notifications"),
  name: "Notifications",
};
export const DefaultPhone: Story = {
  ...story("default", "Notifications on a phone", true),
  name: "Notifications on a phone",
};
export const RequestEmail: Story = {
  ...story("request-email", "Request email preview"),
  name: "Request email preview",
};
export const RequestEmailPhone: Story = {
  ...story("request-email", "Request email preview on a phone", true),
  name: "Request email preview on a phone",
};
export const WaitingOff: Story = {
  ...story("waiting-off", "Waiting on you off"),
  name: "Waiting on you off",
};
export const WaitingOffPhone: Story = {
  ...story("waiting-off", "Waiting on you off on a phone", true),
  name: "Waiting on you off on a phone",
};
export const Digest: Story = {
  ...story("digest", "Summary email on"),
  name: "Summary email on",
};
export const DigestPhone: Story = {
  ...story("digest", "Summary email on on a phone", true),
  name: "Summary email on on a phone",
};
export const DigestOff: Story = {
  ...story("digest-off", "Summary email off"),
  name: "Summary email off",
};
export const DigestOffPhone: Story = {
  ...story("digest-off", "Summary email off on a phone", true),
  name: "Summary email off on a phone",
};
export const Weekly: Story = {
  ...story("weekly", "Weekly summary email"),
  name: "Weekly summary email",
};
export const WeeklyPhone: Story = {
  ...story("weekly", "Weekly summary email on a phone", true),
  name: "Weekly summary email on a phone",
};
export const Muted: Story = {
  ...story("muted", "Muted items"),
  name: "Muted items",
};
export const MutedPhone: Story = {
  ...story("muted", "Muted items on a phone", true),
  name: "Muted items on a phone",
};
export const AlwaysSent: Story = {
  ...story("always-sent", "Always sent"),
  name: "Always sent",
};
export const AlwaysSentPhone: Story = {
  ...story("always-sent", "Always sent on a phone", true),
  name: "Always sent on a phone",
};
export const WorstCase: Story = {
  ...story("worst-case", "Long names and time zone"),
  name: "Long names and time zone",
};
export const WorstCasePhone: Story = {
  ...story("worst-case", "Long names and time zone on a phone", true),
  name: "Long names and time zone on a phone",
};
export const Loading: Story = {
  ...story("loading", "Loading"),
  name: "Loading",
};
export const LoadingPhone: Story = {
  ...story("loading", "Loading on a phone", true),
  name: "Loading on a phone",
};
export const NotFound: Story = {
  ...story("unknown", "Not found"),
  name: "Not found",
};
export const NotFoundPhone: Story = {
  ...story("unknown", "Not found on a phone", true),
  name: "Not found on a phone",
};
export const NoAccess: Story = {
  ...story("no-access", "No access"),
  name: "No access",
};
export const NoAccessPhone: Story = {
  ...story("no-access", "No access on a phone", true),
  name: "No access on a phone",
};
export const Offline: Story = {
  ...story("offline", "Offline"),
  name: "Offline",
};
export const OfflinePhone: Story = {
  ...story("offline", "Offline on a phone", true),
  name: "Offline on a phone",
};
export const OfflineCached: Story = {
  ...story("offline-cached", "Offline · last view"),
  name: "Offline · last view",
};
export const OfflineCachedPhone: Story = {
  ...story("offline-cached", "Offline · last view on a phone", true),
  name: "Offline · last view on a phone",
};
export const ReadOnly: Story = {
  ...story("read-only", "Read only"),
  name: "Read only",
};
export const ReadOnlyPhone: Story = {
  ...story("read-only", "Read only on a phone", true),
  name: "Read only on a phone",
};
export const MeIndexPhone: Story = {
  ...story("me-index", "Me on a phone", true),
  name: "Me on a phone",
};
export const RequestEmailOnly: Story = {
  ...story("request-only", "Request email only"),
  name: "Request email only",
};
export const RequestEmailOnlyPhone: Story = {
  ...story("request-only", "Request email only on a phone", true),
  name: "Request email only on a phone",
};

export const PreferencesAfterReconnect: Story = {
  ...story("offline-cached", "Preferences after reconnecting"),
  play: async ({ canvas, userEvent }) => {
    const digest = canvas.getByRole("switch", { name: "Summary email" });
    await expect(digest).toBeDisabled();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await expect(digest).toBeEnabled();
    await userEvent.click(digest);
    await expect(digest).not.toBeChecked();
    const waiting = canvas.getByRole("switch", { name: "Request emails" });
    await userEvent.click(waiting);
    await expect(waiting).not.toBeChecked();
    await expect(digest).not.toBeChecked();
  },
};
