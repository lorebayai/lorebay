import { userEvent } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import {
  ArrowLeft,
  Bot,
  KeyRound,
  List,
  Mail,
  Monitor,
  Users,
} from "lucide-react";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import { SlotPlaceholder } from "../../primitives/slot-placeholder";
import { Icon } from "../../icon";
import {
  SettingsLayout,
  SettingsOrganizationIndex,
  SettingsHandoff,
  SettingsLayoutNote,
  SettingsPhoneLayout,
  SettingsPhoneRow,
  type SettingsIndexSection,
} from "./index";
import styles from "./settings-layout-stories.module.css";

const meta = {
  title: "Patterns/SettingsLayout",
  component: SettingsLayout,
  parameters: { layout: "fullscreen" },
  tags: ["autodocs"],
} satisfies Meta<typeof SettingsLayout>;

export default meta;
type Story = StoryObj;

function PhoneExample({
  title,
  summary = "Chrome on macOS",
}: {
  title?: string;
  summary?: ReactNode;
}) {
  return (
    <div className={styles.frame}>
      <SettingsPhoneLayout
        backLabel="Me"
        className={styles.phone}
        header={<strong>Rowanfield</strong>}
        footer={<span className={styles.footer}>Me</span>}
        title={title}
        pages={{
          security: {
            title: "Sign-in & security",
            children: <p>Chrome on macOS · This browser</p>,
          },
        }}
      >
        {(openPage) => (
          <>
            <SettingsPhoneRow
              label="Where you're signed in"
              leading={<Icon icon={Monitor} />}
              summary={summary}
              onClick={(event) => {
                openPage("security", event);
              }}
            />
            <SettingsLayoutNote icon={Monitor}>
              Tokens and account deletion are on a computer.
            </SettingsLayoutNote>
          </>
        )}
      </SettingsPhoneLayout>
    </div>
  );
}

function Example({
  settingsTitle,
  title,
  children,
}: {
  settingsTitle: string;
  title: string;
  children: string;
}) {
  return (
    <SettingsLayout
      settingsTitle={settingsTitle}
      title={title}
      sidebar={<strong>{settingsTitle}</strong>}
      phone={<PhoneExample />}
    >
      <p>{children}</p>
      <SettingsLayoutNote icon={Mail}>
        Security emails are always sent.
      </SettingsLayoutNote>
    </SettingsLayout>
  );
}

export const Individual: Story = {
  render: () => (
    <Example settingsTitle="Settings" title="Sign-in & security">
      Any one of these signs you in.
    </Example>
  ),
};

export const Organization: Story = {
  render: () => (
    <Example settingsTitle="Rowanfield settings" title="Members">
      Jordan Ellis · Admin
    </Example>
  ),
};

export const PersonalNamespace: Story = {
  render: () => (
    <SettingsLayout
      settingsTitle="elena settings"
      title="elena settings"
      sidebar={<strong>elena settings</strong>}
      phone={<SlotPlaceholder name="settingsNavItems" />}
    >
      <SlotPlaceholder name="settingsNavItems" />
    </SettingsLayout>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <PhoneExample />,
};

export const PhoneOrganization: Story = {
  ...Phone,
  render: () => <PhoneExample title="Rowanfield settings" />,
};

export const PhoneDrillDown: Story = {
  ...Phone,
  play: async ({ canvas }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: /Where you're signed in/ }),
    );
  },
};

export const WorstCase: Story = {
  ...Phone,
  render: () => (
    <PhoneExample
      title="Northwind Industries Holdings International settings"
      summary={
        <bdi>
          aleksandra.
          <wbr />
          wisniewska-
          <wbr />
          kowalczyk@
          <wbr />
          northwind-
          <wbr />
          industries.
          <wbr />
          example.
          <wbr />
          com
        </bdi>
      }
    />
  ),
};

export const InShell: Story = {
  render: () => (
    <SettingsLayout
      composition="shell"
      compact={false}
      title="Notifications"
      render={<main aria-label="Notification settings" />}
    >
      <p>These choices apply in every organization.</p>
    </SettingsLayout>
  ),
};

export const InShellOnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <SettingsLayout
      composition="shell"
      compact
      title="Александра Вишневская-Ковальчик"
      render={<main aria-label="Profile settings" />}
      back={<IconButton label="Back" icon={ArrowLeft} />}
      headerAction={<Button size="touch">Edit profile</Button>}
    >
      <p>Choose how your name appears in Lorebay.</p>
    </SettingsLayout>
  ),
};

const organizationSections: readonly SettingsIndexSection[] = [
  { id: "members", label: "Members", icon: Users, href: "#" },
  { id: "audit-log", label: "Audit log", icon: List, href: "#" },
  { id: "agents", label: "Agents", icon: Bot, href: "#" },
];
const organizationComputerOnly = [
  "role changes",
  "removal",
  "the audit log",
  "Agents",
];

function OrganizationPhoneExample({
  approval,
  long,
  zoom,
}: {
  approval?: boolean;
  long?: boolean;
  zoom?: boolean;
}) {
  const name = long ? "Rowanfield 高橋設計 Studio International" : "Rowanfield";
  const [index, openIndex] = useState(false);
  return (
    <div className={styles.orgFrame} data-zoom={zoom || undefined}>
      <SettingsLayout
        composition="organization"
        compact
        title={index ? `${name} settings` : "Agents"}
      >
        {index ? (
          <SettingsOrganizationIndex
            label={`${name} settings`}
            sections={organizationSections}
            requests={{ href: "#inbox", count: 2 }}
            computerOnly={organizationComputerOnly}
          />
        ) : (
          <SettingsHandoff
            icon={Monitor}
            message="Manage agents on a computer."
            backLabel={`Back to ${name} settings`}
            onBack={() => {
              openIndex(true);
            }}
            action={
              approval
                ? {
                    label: "Open the request in Inbox",
                    onClick: () => {
                      openIndex(true);
                    },
                  }
                : undefined
            }
          />
        )}
      </SettingsLayout>
    </div>
  );
}

export const OrganizationHandoff: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <OrganizationPhoneExample />,
};

export const HandoffLink: Story = {
  name: "Computer-only page with a link back",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.orgFrame}>
      <SettingsLayout composition="organization" compact title="Reports">
        <SettingsHandoff
          icon={Monitor}
          message="Open reports on a computer."
          backLabel="Back to Settings"
          backHref="#settings"
        />
      </SettingsLayout>
    </div>
  ),
};

export const HandoffWithoutBack: Story = {
  name: "Computer-only page with no way back",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.orgFrame}>
      <SettingsLayout composition="organization" compact title="Reports">
        <SettingsHandoff icon={Monitor} message="Open reports on a computer." />
      </SettingsLayout>
    </div>
  ),
};

export const OrganizationHandoffWithAction: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <OrganizationPhoneExample approval long />,
};

export const OrganizationHandoffLargeText: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <OrganizationPhoneExample approval long zoom />,
};

export const OrganizationPhoneIndex: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.orgFrame}>
      <SettingsLayout
        composition="organization"
        compact
        title="Rowanfield settings"
      >
        <SettingsOrganizationIndex
          label="Rowanfield settings"
          sections={organizationSections}
          requests={{ href: "#inbox", count: 3 }}
          computerOnly={organizationComputerOnly}
        />
      </SettingsLayout>
    </div>
  ),
};

export const TokensOnAComputer: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: function TokensHandoff() {
    const [index, setIndex] = useState(false);
    return (
      <div className={styles.orgFrame}>
        <SettingsLayout
          composition="shell"
          compact
          title={index ? "Settings" : "Tokens"}
        >
          {index ? (
            <Button
              size="page-action"
              onClick={() => {
                setIndex(false);
              }}
            >
              Tokens
            </Button>
          ) : (
            <SettingsHandoff
              icon={KeyRound}
              message="Open Tokens in Settings on a computer."
              backLabel="Back to Settings"
              onBack={() => {
                setIndex(true);
              }}
            />
          )}
        </SettingsLayout>
      </div>
    );
  },
};
