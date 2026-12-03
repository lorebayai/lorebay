import type { Meta, StoryObj } from "@storybook/react-vite";
import { CircleCheck, Download, MessageSquareText } from "lucide-react";
import { cloneElement, type ReactNode, useState } from "react";
import { Spot } from "../../../brand/spots";
import { StatePanel } from "../../../patterns/empty-state/state-panel";
import { ErrorState } from "../../../patterns/error-state";
import { Button } from "../../../primitives/button";
import { Link } from "../../../primitives/link";
import { MenuItem } from "../../../primitives/menu";
import {
  NotificationBell,
  type NotificationBellProps,
} from "../notification-bell";
import { NotificationItem } from "../notification-item";
import { notificationExamples } from "../notification-item/notification-item.stories";
import { InboxPanel, type InboxPanelProps } from "./inbox-panel";

const recentNotifications = [
  { ...notificationExamples.changes, id: "deploy", unread: true },
  { ...notificationExamples.approval, id: "onboarding", unread: true },
  { ...notificationExamples.export, id: "export", unread: false },
  { ...notificationExamples.comment, id: "incident", unread: false },
];

const earlierNotifications: typeof recentNotifications = [
  {
    id: "incident-approval",
    title: "Priya Nair approved Incident review: dispatch outage",
    body: "The incident review is ready to share with Rowanfield.",
    time: "Yesterday",
    dateTime: "2026-11-17T13:15:00Z",
    icon: CircleCheck,
    link: <a href="#incident-review" />,
    unread: false,
  },
  {
    id: "onboarding-comment",
    title: "Miles Carter commented on Crew setup for dispatchers",
    body: "Miles suggested adding links to the teams directory and release notes.",
    time: "Monday",
    dateTime: "2026-11-16T15:00:00Z",
    icon: MessageSquareText,
    link: <a href="#onboarding" />,
    unread: false,
  },
  {
    id: "tidewater-export",
    title: "Export ready for Tidewater Studio",
    body: "Download it within 7 days.",
    time: "Monday",
    dateTime: "2026-11-16T10:45:00Z",
    icon: Download,
    link: <a href="#export" />,
    unread: false,
  },
  {
    id: "deploy-comment",
    title: "Elena Ortiz commented on Crew release checklist",
    body: "Elena linked the release calendar for Rowanfield.",
    time: "Friday",
    dateTime: "2026-11-13T16:20:00Z",
    icon: MessageSquareText,
    link: <a href="#deploy-checklist" />,
    unread: false,
  },
];

const settingsLink = (
  <Link href="#notification-settings">Notification settings</Link>
);
const caughtUp = (
  <StatePanel
    placement="inline"
    headingLevel={3}
    picture={<Spot name="empty" size="lg" />}
    title="You're all caught up"
    description="New notifications will show up here."
    action={settingsLink}
  />
);

export function InboxExample({
  status = "ready",
  title = "Notifications",
  loadingLabel = "Loading notifications",
  allRead = false,
  longContent = false,
  earlierCount = 0,
  bell,
}: Pick<Partial<InboxPanelProps>, "status" | "title" | "loadingLabel"> & {
  allRead?: boolean;
  longContent?: boolean;
  earlierCount?: number;
  bell?: Omit<NotificationBellProps, "children"> & { children?: ReactNode };
}) {
  const [inboxSeen, setInboxSeen] = useState(
    bell?.open ?? bell?.defaultOpen ?? false,
  );
  const [notifications, setNotifications] = useState(() =>
    (longContent
      ? [{ ...notificationExamples.long, id: "deploy", unread: true }]
      : [...recentNotifications, ...earlierNotifications.slice(0, earlierCount)]
    ).map((notification) => ({
      ...notification,
      unread: !allRead && notification.unread,
    })),
  );
  const [hasMore, setHasMore] = useState(!longContent);
  const panelStatus =
    status === "ready" && notifications.length === 0 ? "empty" : status;
  const hasUnread = notifications.some(({ unread }) => unread);

  function markAllRead() {
    setNotifications((current) =>
      current.map((item) => ({ ...item, unread: false })),
    );
  }

  function loadMore() {
    setNotifications((current) => [
      ...current,
      ...earlierNotifications.slice(earlierCount),
    ]);
    setHasMore(false);
  }

  function setUnread(id: string, unread: boolean) {
    setNotifications((current) =>
      current.map((item) => (item.id === id ? { ...item, unread } : item)),
    );
  }

  function archive(id: string) {
    setNotifications((current) => current.filter((item) => item.id !== id));
  }

  const panel = (
    <InboxPanel
      title={title}
      loadingLabel={loadingLabel}
      status={panelStatus}
      empty={caughtUp}
      actions={
        panelStatus === "ready" && hasUnread ? (
          <Button size="sm" variant="ghost" onClick={markAllRead}>
            Mark all as read
          </Button>
        ) : undefined
      }
      footer={
        panelStatus === "ready" ? (
          <>
            {hasMore && (
              <Button size="sm" variant="ghost" onClick={loadMore}>
                Load more
              </Button>
            )}
            {settingsLink}
          </>
        ) : undefined
      }
    >
      {notifications.map(({ id, unread, link, ...notification }) => (
        <NotificationItem
          key={id}
          {...notification}
          {...(unread ? { unread, unreadLabel: "Unread" } : { unread })}
          link={cloneElement(link, {
            onClick: () => {
              setUnread(id, false);
            },
          })}
          actionsLabel={`Actions for ${notification.title}`}
          actions={
            <>
              <MenuItem
                value="toggle-read"
                onSelect={() => {
                  setUnread(id, !unread);
                }}
              >
                {unread ? "Mark as read" : "Mark as unread"}
              </MenuItem>
              <MenuItem
                value="archive"
                onSelect={() => {
                  archive(id);
                }}
              >
                Archive
              </MenuItem>
            </>
          }
        />
      ))}
    </InboxPanel>
  );

  if (!bell) return panel;

  return (
    <NotificationBell
      {...bell}
      label={inboxSeen ? "Notifications, none unseen" : bell.label}
      unseenCount={inboxSeen ? 0 : bell.unseenCount}
      onOpenChange={(open, details) => {
        bell.onOpenChange?.(open, details);
        if (open && !details.canceled) setInboxSeen(true);
      }}
    >
      {bell.children ?? panel}
    </NotificationBell>
  );
}

const meta = {
  title: "Blocks/Notifications/InboxPanel",
  component: InboxPanel,
  tags: ["autodocs"],
  excludeStories: ["InboxExample"],
  args: {
    title: "Notifications",
    status: "ready",
    loadingLabel: "Loading notifications",
  },
  decorators: [
    (Story) => (
      <NotificationBell label="Notifications" unseenCount={0} defaultOpen>
        <Story />
      </NotificationBell>
    ),
  ],
} satisfies Meta<typeof InboxPanel>;

export default meta;
type Story = StoryObj<typeof meta>;

export const WithUnread: Story = {
  render: (args) => <InboxExample {...args} />,
};

export const AllRead: Story = {
  render: (args) => <InboxExample {...args} allRead />,
};

export const Empty: Story = { args: { status: "empty", empty: caughtUp } };

export const Loading: Story = { args: { status: "loading" } };

export const LoadError: Story = {
  args: {
    status: "error",
    error: (
      <ErrorState
        kind="error"
        placement="inline"
        title="Notifications couldn't load"
        description="Try loading your notifications again."
        action={<Button variant="primary">Try again</Button>}
      />
    ),
  },
};

export const LoadMore: Story = {
  render: (args) => <InboxExample {...args} earlierCount={2} />,
};

export const LongContent: Story = {
  args: { title: "Notifications for Rowanfield collaborators" },
  render: (args) => <InboxExample {...args} longContent />,
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
