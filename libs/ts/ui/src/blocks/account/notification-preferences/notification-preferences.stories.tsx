"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { Seal } from "../../../brand/seal";
import { StatePanel } from "../../../patterns/empty-state/state-panel";
import { SettingsSection } from "../../../patterns/settings-section";
import { Button } from "../../../primitives/button";
import {
  NotificationPreferences,
  type NotificationCategoryOption,
} from "./notification-preferences";

const categories: readonly NotificationCategoryOption[] = [
  {
    key: "review_requests",
    name: "Reviews requested from you",
    description: "Get an email when someone asks you to review a page.",
    email: true,
  },
  {
    key: "page_comments",
    name: "Comments on your pages",
    description: "Get an email when someone comments on a page you wrote.",
    email: false,
  },
  {
    key: "followed_page_activity",
    name: "Activity on pages you follow",
    description:
      "Get an email when someone requests changes or approves a page you follow.",
    email: true,
  },
];

const meta = {
  title: "Blocks/Account/NotificationPreferences",
  component: NotificationPreferences,
  tags: ["autodocs"],
  args: {
    legend: "Email notifications",
    categories,
  },
} satisfies Meta<typeof NotificationPreferences>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  render: (args) => (
    <SettingsSection title="Email notifications">
      <NotificationPreferences {...args} />
    </SettingsSection>
  ),
};

export const AllOff: Story = {
  args: {
    categories: categories.map((category) => ({ ...category, email: false })),
  },
};

export const Disabled: Story = {
  args: { disabled: true },
};

export const Empty: Story = {
  args: {
    categories: [],
    empty: (
      <StatePanel
        placement="page"
        headingLevel={2}
        picture={<Seal pose="empty" size="empty" />}
        title="Email notifications"
        description="You don’t have any email notifications to manage yet."
      />
    ),
  },
};

export const InForm: Story = {
  render: (args) => (
    <form
      onSubmit={(event) => {
        event.preventDefault();
      }}
    >
      <SettingsSection title="Email notifications">
        <NotificationPreferences {...args} />
        <div style={{ marginBlockStart: "var(--space-md)" }}>
          <Button type="submit" variant="primary">
            Save preferences
          </Button>
        </div>
      </SettingsSection>
    </form>
  ),
};

export const LongContent: Story = {
  args: {
    categories: [
      {
        key: "followed_page_activity",
        name: "Activity on Crew setup for dispatchers and every other page you follow at Rowanfield",
        description:
          "Get an email when someone requests changes or approves a page you follow, including Crew release checklist and Incident review: dispatch outage.",
        email: true,
      },
    ],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
