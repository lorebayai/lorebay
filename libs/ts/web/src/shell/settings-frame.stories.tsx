import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { ProfileStory } from "../sample/me-page";
import { settingsStoryFrame } from "../sample/settings";
import { AddressStateView } from "./not-found/address-state-view";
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
  current = false,
  empty = false,
}: {
  kind: "person" | "org" | "personal";
  identity: { name: string; initial: string };
  entries: readonly string[];
  index?: boolean;
  current?: boolean;
  empty?: boolean;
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
      released={
        empty
          ? new Set(["web", "web_api", "namespace_settings"])
          : frame.released
      }
      screen={
        current
          ? `host:${entries[0] ?? ""}`
          : empty
            ? undefined
            : person
              ? "profile"
              : "members"
      }
      composition={person ? "shell" : "organization"}
      title={
        current ? (entries[0] ?? title) : empty ? "Unlisted section" : title
      }
      initialIndex={index ? (person ? "me" : "namespace") : undefined}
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

const hostSection = {
  kind: "person",
  identity: world.me,
  entries: ["Host section"],
  current: true,
} as const;
export const HostSection: Story = {
  render: () => <SectionsStory {...hostSection} />,
};
export const HostSectionPhone: Story = {
  name: "Host section on a phone",
  render: () => <SectionsStory {...hostSection} index />,
  globals: phone,
};
export const NamespaceHostSection: Story = {
  render: () => (
    <SectionsStory {...hostSection} kind="org" identity={world.org} />
  ),
};
export const NamespaceHostSectionPhone: Story = {
  name: "Namespace host section on a phone",
  render: () => (
    <SectionsStory {...hostSection} kind="org" identity={world.org} index />
  ),
  globals: phone,
};
export const EmptyFill: Story = {
  render: () => (
    <SectionsStory kind="org" identity={world.org} entries={[]} empty />
  ),
};
export const EmptyFillPhone: Story = {
  name: "Empty fill on a phone",
  render: () => (
    <SectionsStory kind="org" identity={world.org} entries={[]} empty />
  ),
  globals: phone,
};
function FailureStory() {
  const frame = settingsStoryFrame(undefined, {
    singleKeyShortcuts: false,
    onSingleKeyShortcutsChange: () => undefined,
    onNavigate: () => undefined,
  });
  return (
    <SettingsFrame {...frame} title="Settings" unavailable>
      {({ compact }) => (
        <AddressStateView
          state="error"
          phone={compact}
          retryHref="/settings/profile"
        />
      )}
    </SettingsFrame>
  );
}
export const ReadFailure: Story = { render: () => <FailureStory /> };
export const ReadFailurePhone: Story = {
  name: "Read failure on a phone",
  render: () => <FailureStory />,
  globals: phone,
};
