import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { ProfileStory } from "../sample/me-page";
import { settingsStoryFrame } from "../sample/settings";
import { SettingsFrame } from "./settings-frame";

const meta = {
  title: "Shell/Settings",
  component: ProfileStory,
  parameters: { layout: "fullscreen" },
  args: { initial: "default" },
} satisfies Meta<typeof ProfileStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Profile: Story = {
  args: {
    initial: "default",
    settingsNavItems: [
      {
        id: "settingsNavItems",
        label: "‹settingsNavItems›",
        href: "#settingsNavItems",
      },
    ],
  },
};

export const MeOnAPhone: Story = {
  name: "Me on a phone",
  args: { initial: "me-index" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const phone = { viewport: { value: "phone", isRotated: false } };
const manyEntries = Array.from(
  { length: 16 },
  (_, index) => `‹settingsNavItems› ${String(index + 1)}`,
);

function SectionsStory({
  kind,
  identity,
  entries,
  index,
}: {
  kind: "person" | "org" | "personal";
  identity: { name: string; initial: string };
  entries: readonly string[];
  index?: boolean;
}) {
  const frame = settingsStoryFrame(undefined, {
    singleKeyShortcuts: true,
    onSingleKeyShortcutsChange: () => undefined,
    onNavigate: () => undefined,
  });
  const person = kind === "person";
  const title =
    kind === "person"
      ? "Profile"
      : kind === "org"
        ? "Members"
        : "‹settingsNavItems›";
  return (
    <SettingsFrame
      {...frame}
      viewer={person ? { ...frame.viewer, ...identity } : frame.viewer}
      namespace={person ? frame.namespace : { ...frame.namespace, ...identity }}
      settingsNamespace={
        person
          ? undefined
          : {
              slug: world.org.slug,
              kind,
              permissions: new Set([
                "read_tenant",
                "manage_members",
                "manage_agents",
                "read_audit_log",
              ]),
            }
      }
      settingsNavItems={entries.map((label) => ({
        id: label,
        label,
        href: "#settingsNavItems",
      }))}
      screen={person ? "profile" : "members"}
      composition={person ? "shell" : "organization"}
      title={title}
      initialIndex={index ? "namespace" : undefined}
    >
      <p>The section's own page.</p>
    </SettingsFrame>
  );
}

const longOrg = {
  kind: "org",
  identity: world.worstCase.org,
  entries: [
    "‹settingsNavItems› with a longer name",
    "‹settingsNavItemsAsOneUnbrokenWord›",
  ],
} as const;
const personalNamespace = {
  kind: "personal",
  identity: { name: world.me.personal, initial: world.me.initial },
  entries: manyEntries,
} as const;

export const LongNames: Story = {
  name: "Long names",
  render: () => <SectionsStory {...longOrg} />,
};
export const LongNamesPhone: Story = {
  name: "Long names on a phone",
  render: () => <SectionsStory {...longOrg} index />,
  globals: phone,
};
export const ManyEntries: Story = {
  name: "Many entries in a Personal namespace",
  render: () => <SectionsStory {...personalNamespace} />,
};
export const ManyEntriesPhone: Story = {
  name: "Many entries in a Personal namespace on a phone",
  render: () => <SectionsStory {...personalNamespace} index />,
  globals: phone,
};
export const LongPersonName: Story = {
  name: "A long person's name and many entries",
  render: () => (
    <SectionsStory
      kind="person"
      identity={world.worstCase.long}
      entries={manyEntries}
    />
  ),
};
