import type { Meta, StoryObj } from "@storybook/react-vite";
import { world } from "@lorebay/ui/story-data";
import { routePath } from "../../../../routes";
import {
  everySurface,
  noSpacesFrame,
  sampleNavigation,
} from "../../../../sample/frame";
import { activityTime, serverUpdates } from "../../../../sample/inbox";
import { personalSpaceNamespace } from "../../../../sample/personal-space";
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

const unreadIds = new Set(
  serverUpdates.filter((item) => item.unread).map((item) => item.id),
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
    rows: serverUpdates,
    unread: unreadIds,
    actors: sampleActors,
    org: orgActor,
    readTime: activityTime,
    inboxHref: routePath("inbox"),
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
  args: { rows: [], unread: new Set() },
};
