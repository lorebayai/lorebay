import { Button } from "@lorebay/ui/button";
import { ErrorState } from "@lorebay/ui/error-state";
import { Skeleton } from "@lorebay/ui/skeleton";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { SettingsTray } from "@lorebay/ui/tray";
import { useState } from "react";
import { LinkNoticeView } from "./link-notice/link-notice-view";
import { SettingsSectionExample } from "../sample/settings-sections";
import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { ProfileStory } from "../sample/me-page";
import { OrgMembersStory } from "../sample/members-story";
import { personalSpaceNamespace } from "../sample/personal-space";
import { everySurface } from "../sample/frame";
import { settingsStoryFrame } from "../sample/settings";
import type { NavEntry } from "../slots";
import { SettingsFrame } from "./settings-frame";
import styles from "./settings-frame.module.css";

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
  args: {
    initial: "me-index",
    released: everySurface,
    pluginCommandsHref: "#plugin-commands",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const phone = { viewport: { value: "phone", isRotated: false } };
const manyEntries = Array.from(
  { length: 16 },
  (_, index) => `‹settingsNavItems› ${String(index + 1)}`,
);

function navEntries(labels: readonly string[]): readonly NavEntry[] {
  return labels.map((label) => ({
    id: label,
    label,
    href: `#${encodeURIComponent(label)}`,
  }));
}

function SectionsStory({
  kind,
  identity,
  entries,
  index,
  empty = false,
  state = "ready",
  collectionEmpty = false,
}: {
  kind: "person" | "org" | "personal";
  identity: { name: string; initial: string };
  entries: readonly string[];
  index?: boolean;
  empty?: boolean;
  state?: "ready" | "error" | "loading";
  collectionEmpty?: boolean;
}) {
  const [failed, setFailed] = useState(state === "error");
  const frame = settingsStoryFrame(undefined, {
    singleKeyShortcuts: true,
    onSingleKeyShortcutsChange: () => undefined,
    onNavigate: () => undefined,
  });
  const person = kind === "person";
  const label = empty
    ? "Language and region"
    : person
      ? "Working hours"
      : (entries.find((entry) => entry === "Calendars") ??
        entries[0] ??
        "Calendars");
  return (
    <SettingsFrame
      {...frame}
      pluginCommandsHref="#plugin-commands"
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
      settingsNavItems={navEntries(entries)}
      released={
        empty
          ? new Set(["web", "web_api", "namespace_settings"])
          : frame.released
      }
      screen={empty ? undefined : `host:${label}`}
      composition={person ? "shell" : "organization"}
      title={label}
      initialIndex={index ? (person ? "me" : "namespace") : undefined}
    >
      {failed ? (
        <ErrorState
          className={styles.sectionFailure}
          variant="error"
          appearance="shell"
          headingLevel={2}
          title="Calendars didn't load"
          detail="Try again in a moment."
          action={
            <Button
              variant="primary"
              onClick={() => {
                setFailed(false);
              }}
            >
              Try again
            </Button>
          }
        />
      ) : state === "loading" ? (
        <SettingsTray heading="Calendars">
          <SettingsRow
            empty
            value={
              <Skeleton
                shape="block"
                style={{ blockSize: "var(--space-control-lg)" }}
              />
            }
          />
          <SettingsRow
            empty
            value={
              <Skeleton
                shape="block"
                style={{ blockSize: "var(--space-control-lg)" }}
              />
            }
          />
        </SettingsTray>
      ) : (
        <SettingsSectionExample
          section={empty ? "language" : person ? "working-hours" : "calendars"}
          empty={collectionEmpty}
          personal={kind === "personal"}
          namespaceName={identity.name}
        />
      )}
    </SettingsFrame>
  );
}

const longOrgEntries = navEntries([
  "‹settingsNavItems› with a longer name",
  "‹settingsNavItemsAsOneUnbrokenWord›",
]);
const personalNamespace = {
  kind: "personal",
  identity: {
    name: personalSpaceNamespace.name,
    person: personalSpaceNamespace.person,
    initial: world.me.initial,
  },
  entries: ["Calendars", ...manyEntries.slice(0, 15)],
} as const;
const hostSection = {
  kind: "person",
  identity: { ...world.me, initial: "EO" },
  entries: ["Working hours"],
} as const;
const namespaceSection = {
  kind: "org",
  identity: world.org,
  entries: ["Calendars"],
} as const;

export const LongNames: Story = {
  name: "Long names",
  render: () => (
    <OrgMembersStory
      state="default"
      actorId="jordan"
      organization={world.worstCase.org}
      settingsNavItems={longOrgEntries}
    />
  ),
};
export const LongNamesPhone: Story = {
  name: "Long names on a phone",
  render: () => (
    <OrgMembersStory
      state="settings-index"
      phone
      actorId="jordan"
      organization={world.worstCase.org}
      settingsNavItems={longOrgEntries}
    />
  ),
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
  args: {
    initial: "worst-case",
    settingsNavItems: navEntries(manyEntries),
  },
};
export const HostSection: Story = {
  render: () => <SectionsStory {...hostSection} />,
};
export const HostSectionPhone: Story = {
  name: "Host section on a phone",
  render: () => <SectionsStory {...hostSection} index />,
  globals: phone,
};
export const NamespaceHostSection: Story = {
  render: () => <SectionsStory {...namespaceSection} />,
};
export const NamespaceHostSectionPhone: Story = {
  name: "Namespace host section on a phone",
  render: () => <SectionsStory {...namespaceSection} index />,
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
export const SectionReadFailure: Story = {
  render: () => <SectionsStory {...namespaceSection} state="error" />,
};
export const SectionReadFailurePhone: Story = {
  render: () => <SectionsStory {...namespaceSection} state="error" />,
  globals: phone,
};
export const Loading: Story = {
  render: () => <SectionsStory {...namespaceSection} state="loading" />,
};
export const LoadingPhone: Story = {
  render: () => <SectionsStory {...namespaceSection} state="loading" />,
  globals: phone,
};
export const EmptyCalendars: Story = {
  render: () => <SectionsStory {...namespaceSection} collectionEmpty />,
};
export const EmptyCalendarsPhone: Story = {
  render: () => <SectionsStory {...namespaceSection} collectionEmpty />,
  globals: phone,
};

function NoticeStory() {
  const frame = settingsStoryFrame(undefined, {
    singleKeyShortcuts: true,
    onSingleKeyShortcutsChange: () => undefined,
    onNavigate: () => undefined,
  });
  return (
    <SettingsFrame
      {...frame}
      pluginCommandsHref="#plugin-commands"
      title="Tokens"
      screen="tokens"
    >
      <LinkNoticeView
        address="https://lorebay.example.com/settings/tokens"
        frame="shell"
        settings
      />
    </SettingsFrame>
  );
}
export const Notice: Story = { render: () => <NoticeStory /> };
export const NoticePhone: Story = {
  render: () => <NoticeStory />,
  globals: phone,
};
