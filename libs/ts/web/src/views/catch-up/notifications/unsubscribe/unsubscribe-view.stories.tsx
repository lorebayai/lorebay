import { expect } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  UnsubscribeStory,
  type UnsubscribeState,
} from "../../../../sample/ways-in-unsubscribe-story";

const meta = {
  title: "Catch-up/Notifications/Unsubscribe",
  component: UnsubscribeStory,
  parameters: { layout: "fullscreen" },
  args: { state: "confirm" },
} satisfies Meta<typeof UnsubscribeStory>;

export default meta;
type Story = StoryObj<typeof meta>;

function story(state: UnsubscribeState, phone = false): Story {
  return {
    args: { state },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Confirm: Story = { ...story("confirm"), name: "Asks first" };
export const ConfirmPhone: Story = {
  ...story("confirm", true),
  name: "Asks first on a phone",
};

export const Off: Story = { ...story("off"), name: "Request emails are off" };
export const OffPhone: Story = {
  ...story("off", true),
  name: "Request emails are off on a phone",
};

export const On: Story = {
  ...story("on"),
  name: "Request email settings are unchanged",
};
export const OnPhone: Story = {
  ...story("on", true),
  name: "Request email settings are unchanged on a phone",
};

export const Invalid: Story = { ...story("invalid"), name: "Invalid link" };
export const InvalidPhone: Story = {
  ...story("invalid", true),
  name: "Invalid link on a phone",
};

export const Slow: Story = { ...story("slow"), name: "Slow" };
export const SlowPhone: Story = {
  ...story("slow", true),
  name: "Slow on a phone",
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

export const Digest: Story = {
  ...story("digest"),
  name: "Turn off the summary email",
};
export const DigestPhone: Story = {
  ...story("digest", true),
  name: "Turn off the summary email on a phone",
};

export const DigestOff: Story = {
  ...story("digest-off"),
  name: "Summary email is off",
};
export const DigestOffPhone: Story = {
  ...story("digest-off", true),
  name: "Summary email is off on a phone",
};

export const DigestOn: Story = {
  ...story("digest-on"),
  name: "Summary email settings are unchanged",
};
export const DigestOnPhone: Story = {
  ...story("digest-on", true),
  name: "Summary email settings are unchanged on a phone",
};

export const WorstCase: Story = { ...story("worst-case"), name: "Long token" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Long token on a phone",
};

async function keepAndRetry(
  { canvas, userEvent }: Parameters<NonNullable<Story["play"]>>[0],
  category: "requests" | "digest",
) {
  const request = category === "requests";
  const off = request ? /Turn them off/ : /Turn it off/;
  await userEvent.click(
    canvas.getByRole("button", {
      name: request ? "Keep them on" : "Keep it on",
    }),
  );
  await expect(
    canvas.getByRole("heading", { name: "Your email settings are unchanged." }),
  ).toBeVisible();
  await userEvent.click(canvas.getByText("Unsubscribe story controls"));
  await expect(canvas.getByText("Mock preference writes: 0")).toBeVisible();
  const outcome = canvas.getByRole("combobox", { name: "When it's sent" });
  await userEvent.selectOptions(outcome, "offline");
  await userEvent.click(canvas.getByRole("button", { name: off }));
  await expect(
    await canvas.findByText(/offline, so nothing was sent/i),
  ).toBeVisible();
  await expect(canvas.getByText("Mock preference writes: 0")).toBeVisible();
  await userEvent.selectOptions(outcome, "works");
  await userEvent.click(canvas.getByRole("button", { name: off }));
  await expect(
    await canvas.findByText("Mock preference writes: 1"),
  ).toBeVisible();
  await expect(
    canvas.getByRole("heading", {
      name: request ? /Request emails are off/i : /The summary email is off/i,
    }),
  ).toBeVisible();
}

export const KeepRequestsAndRetry: Story = {
  ...story("confirm"),
  name: "Keep request emails, then retry turning them off",
  play: async (context) => keepAndRetry(context, "requests"),
};

export const KeepDigestAndRetry: Story = {
  ...story("digest"),
  name: "Keep the summary email, then retry turning it off",
  play: async (context) => keepAndRetry(context, "digest"),
};
