import type { Meta, StoryObj } from "@storybook/react-vite";
import { CircleCheck, Download, MessageSquareText } from "lucide-react";
import { MenuItem } from "../../../primitives/menu";
import {
  NotificationItem,
  type NotificationItemProps,
} from "./notification-item";
import styles from "./notification-item.module.css";

export const notificationExamples = {
  changes: {
    title: "Miles Carter requested changes on Crew release checklist",
    body: "Miles asked for a rollback step before the checklist is approved.",
    time: "5 minutes ago",
    dateTime: "2026-11-18T10:25:00Z",
    icon: MessageSquareText,
    link: <a href="#deploy-checklist" />,
  },
  approval: {
    title: "Priya Nair approved Crew setup for dispatchers",
    body: "The page is ready to share with new teammates at Rowanfield.",
    time: "25 minutes ago",
    dateTime: "2026-11-18T10:05:00Z",
    icon: CircleCheck,
    link: <a href="#onboarding" />,
  },
  export: {
    title: "Export ready for Rowanfield",
    body: "Download it within 7 days.",
    time: "1 hour ago",
    dateTime: "2026-11-18T09:30:00Z",
    icon: Download,
    link: <a href="#export" />,
  },
  comment: {
    title: "Elena Ortiz commented on Incident review: dispatch outage",
    body: "Elena added a question about the search recovery timeline.",
    time: "Yesterday",
    dateTime: "2026-11-17T16:00:00Z",
    icon: MessageSquareText,
    link: <a href="#incident-review" />,
  },
  long: {
    title:
      "Miles Carter requested changes on Crew release checklist for search availability, incident recovery, and the Rowanfield release handoff",
    body: "Miles asked Rowanfield to add the rollback owner, document when to pause a release, and describe how to verify search availability after restoring the previous deployment. The update also covers the handoff to Tidewater Studio.",
    time: "5 minutes ago",
    dateTime: "2026-11-18T10:25:00Z",
    icon: MessageSquareText,
    link: <a href="#deploy-checklist" />,
  },
};

const meta = {
  title: "Blocks/Notifications/NotificationItem",
  component: NotificationItem,
  tags: ["autodocs"],
  excludeStories: ["notificationExamples"],
  decorators: [
    (Story) => (
      <ul role="list" className={styles.list}>
        <Story />
      </ul>
    ),
  ],
} satisfies Meta<typeof NotificationItem>;

export default meta;
type Story = StoryObj<NotificationItemProps>;

export const Unread = {
  args: {
    ...notificationExamples.changes,
    link: undefined,
    unread: true,
    unreadLabel: "Unread",
    actionsLabel: "Crew release checklist notification actions",
    actions: (
      <>
        <MenuItem value="read">Mark as read</MenuItem>
        <MenuItem value="archive">Archive</MenuItem>
      </>
    ),
  },
} satisfies Story;

export const Read = {
  args: {
    ...notificationExamples.comment,
    link: undefined,
    actionsLabel: "Incident review notification actions",
    actions: (
      <>
        <MenuItem value="unread">Mark as unread</MenuItem>
        <MenuItem value="archive">Archive</MenuItem>
      </>
    ),
  },
} satisfies Story;

export const WithLink: Story = {
  args: {
    ...Unread.args,
    ...notificationExamples.approval,
    link: <a href="#onboarding">Crew setup for dispatchers</a>,
    actionsLabel: "Onboarding notification actions",
  },
};

export const Export: Story = {
  args: {
    ...Read.args,
    ...notificationExamples.export,
    actionsLabel: "Export notification actions",
  },
};

export const LongContent: Story = {
  args: {
    ...Unread.args,
    ...notificationExamples.long,
    actionsLabel: "Crew release checklist notification actions",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
