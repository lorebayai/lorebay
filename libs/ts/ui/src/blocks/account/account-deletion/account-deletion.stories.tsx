"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { userEvent as storyUserEvent, within } from "storybook/test";
import { AccountDeletion } from "./account-deletion";

const meta = {
  title: "Blocks/Account/AccountDeletion",
  component: AccountDeletion,
  tags: ["autodocs"],
  args: {
    deleteLabel: "Delete account",
    cancelLabel: "Keep account",
    confirmTitle: "Delete your personal account?",
    confirmDescription:
      "Your work stays with each org as a former member's. Agents you sponsor are disconnected.",
    pendingAnnouncement: "Deleting your account",
    blockedTitle: "Your account can't be deleted yet",
    blockedMessage:
      "The server's configuration names you an admin of these orgs. Change it there first.",
  },
} satisfies Meta<typeof AccountDeletion>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const ConfiguredAdmin: Story = {
  args: { blockingOrgs: ["Rowanfield", "Tidewater Studio"] },
};

export const Pending: Story = {
  args: {
    onDelete: () => new Promise((resolve) => setTimeout(resolve, 1500)),
  },
  play: async ({ canvas, canvasElement }) => {
    await storyUserEvent.click(
      canvas.getByRole("button", { name: "Delete account" }),
    );
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await storyUserEvent.click(
      within(dialog).getByRole("button", { name: "Delete account" }),
    );
  },
};

export const OnPhone: Story = {
  args: { defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};

export const LongContent: Story = {
  args: {
    defaultOpen: true,
    deleteLabel: "Delete my personal Lorebay account",
    cancelLabel: "Keep my personal Lorebay account",
    confirmTitle: "Delete your personal account today?",
    confirmDescription:
      "Deleting your account signs you out everywhere today. Your spaces stay with their other members.",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
