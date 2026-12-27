import type { Meta, StoryObj } from "@storybook/react-vite";
import { world } from "@lorebay/ui/story-data";
import { routePath } from "../../../../routes";
import {
  everySurface,
  noSpacesFrame,
  sampleNavigation,
} from "../../../../sample/frame";
import { activityTime } from "../../../../sample/inbox";
import { personalSpaceNamespace } from "../../../../sample/personal-space";
import { listUpdateActivity } from "../../notifications/inbox/activity";
import { PersonalNamespaceUpdatesView } from "./personal-namespace-updates-view";

const withoutPersonalSpaces = new Set(
  [...everySurface].filter((surface) => surface !== "personal_spaces"),
);

const orgActor = {
  name: personalSpaceNamespace.name,
  initial: personalSpaceNamespace.initial,
  type: "org" as const,
};

const sampleActors = {
  [orgActor.name]: orgActor,
};

const now = Date.parse("2026-11-25T14:00:00Z");

const personalUpdates = [
  listUpdateActivity(
    {
      id: "up_security_signin",
      kind: "security",
      label: "",
      text: "New sign-in to your Lorebay account",
      occurred_at: "2026-11-25T13:30:00Z",
      account: true,
      org: null,
      space: null,
      agent: null,
      record_id: null,
      record_title: null,
      record_key: null,
      short_link: null,
      position: "1",
      read: false,
    },
    now,
  ),
  listUpdateActivity(
    {
      id: "up_org_removed",
      kind: "org",
      label: "",
      text: `${world.org.name} removed you`,
      occurred_at: "2026-11-25T12:15:00Z",
      account: false,
      org: { id: world.org.slug, name: world.org.name },
      space: null,
      agent: null,
      record_id: null,
      record_title: null,
      record_key: null,
      short_link: null,
      position: "2",
      read: true,
    },
    now,
  ),
];

const unreadIds = new Set(
  personalUpdates.filter((item) => item.unread).map((item) => item.id),
);

const frame = {
  ...noSpacesFrame,
  namespace: personalSpaceNamespace,
  viewer: {
    name: world.me.name,
    initial: world.me.initial,
    email: world.me.email,
  },
  released: withoutPersonalSpaces,
  singleKeyShortcuts: false,
  onNavigate: () => undefined,
  onSignOut: () => undefined,
};

const meta = {
  title: "Catch-up/Catch up/Personal namespace",
  component: PersonalNamespaceUpdatesView,
  parameters: { layout: "fullscreen" },
  args: {
    title: personalSpaceNamespace.name,
    rows: personalUpdates,
    unread: unreadIds,
    actors: sampleActors,
    org: orgActor,
    readTime: activityTime,
    hasMore: true,
    inboxHref: `${routePath("inbox")}?view=all`,
    navigation: sampleNavigation(frame, () => undefined),
    frame,
  },
} satisfies Meta<typeof PersonalNamespaceUpdatesView>;

export default meta;
type Story = StoryObj<typeof meta>;

export const InboxUpdates: Story = {
  name: "Inbox updates",
};

export const InboxUpdatesPhone: Story = {
  name: "Inbox updates on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = {
  name: "No updates yet",
  args: { rows: [], unread: new Set(), hasMore: false },
  tags: ["rtl"],
};

export const EmptyPhone: Story = {
  name: "No updates yet on a phone",
  args: { ...Empty.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  tags: ["rtl"],
};
