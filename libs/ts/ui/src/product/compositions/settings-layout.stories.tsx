import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Bell,
  Bot,
  Building2,
  House,
  Inbox,
  Info,
  KeyRound,
  Layers,
  List,
  LogOut,
  Monitor,
  Newspaper,
  Search,
  Settings,
  SlidersHorizontal,
  SunMoon,
  User,
  Users,
  Webhook,
  type LucideIcon,
} from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type MouseEventHandler,
  type ReactNode,
} from "react";
import {
  SettingsNav,
  type SettingsNavAccount,
  type SettingsNavEntry,
  type SettingsNavSection,
} from "../../blocks/settings/settings-nav";
import { AppShell } from "../../blocks/shell/app-shell";
import { NamespaceMenuStory } from "../../blocks/shell/app-shell/namespace-menu-story";
import { Icon } from "../../icon";
import {
  SettingsHandoff,
  SettingsLayout,
  SettingsLayoutNote,
  SettingsPhoneLayout,
  SettingsPhoneRow,
  type SettingsPhonePage,
} from "../../patterns/settings-layout";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import { Tag } from "../../primitives/tag";
import { SlotPlaceholder } from "../../primitives/slot-placeholder";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";
import {
  descriptions,
  PersonAvatar,
  SecuritySettings,
  useSecurityExample,
  SettingsPage,
  titles,
} from "./settings-layout-pages";
import {
  Mono,
  phoneViewport,
  SettingsScene,
  SettingsTray,
  type Notify,
} from "./settings-row-states";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import styles from "./settings-layout-stories.module.css";

const meta = {
  title: "Product/Compositions/SettingsLayout",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

type StoryAccount = SettingsNavAccount & { readerId?: string };

const accounts = {
  person: { kind: "person", name: world.me.name, initial: world.me.initial },
  namespace: {
    kind: "namespace",
    name: world.org.name,
    initial: world.org.initial,
    caption: "You're an admin",
    readerId: "jordan",
  },
} satisfies Record<SettingsNavAccount["kind"], StoryAccount>;

const firstPage = {
  person: "sign-in-and-security",
  namespace: "members",
} satisfies Record<SettingsNavAccount["kind"], SettingsNavSection>;

const accountSections = {
  person: [
    "profile",
    "sign-in-and-security",
    "notifications",
    "appearance",
    "tokens",
    "webhooks",
  ],
  namespace: ["members", "audit-log", "agents"],
} as const satisfies Record<
  SettingsNavAccount["kind"],
  readonly SettingsNavSection[]
>;

const serverEntries = [
  { id: "server-entry", label: "‹settingsNavItems›", icon: SlidersHorizontal },
] satisfies SettingsNavEntry[];

function isSettingsNavSection(section: string): section is SettingsNavSection {
  return Object.hasOwn(titles, section);
}

function DesktopSettings({
  account,
  initialSection = firstPage[account.kind],
  sections = accountSections[account.kind],
  entries,
}: {
  account: StoryAccount;
  initialSection?: string;
  sections?: readonly SettingsNavSection[];
  entries?: readonly SettingsNavEntry[];
}) {
  const [section, setSection] = useState<string>(initialSection);
  const coreSection = isSettingsNavSection(section) ? section : undefined;
  return (
    <SettingsScene className={styles.desktop}>
      {(notify) => (
        <SettingsLayout
          settingsTitle={
            account.kind === "person" ? "Settings" : `${account.name} settings`
          }
          title={coreSection ? titles[coreSection] : "‹settingsNavItems›"}
          description={coreSection ? descriptions[coreSection] : undefined}
          sidebar={
            <SettingsNav
              account={account}
              sections={sections}
              entries={entries}
              externals={
                account.kind === "person"
                  ? ["api-reference", "plugin-commands"]
                  : []
              }
              current={section}
              onSelect={setSection}
              onOpenExternal={(destination) => {
                notify(
                  destination === "api-reference"
                    ? "Opens the API reference."
                    : "Opens the plugin's commands.",
                );
              }}
              webhooksTag={<Tag>v2</Tag>}
            />
          }
          phone={
            <PhoneSettings
              notify={notify}
              organization={account.kind === "namespace"}
              sections={sections}
              personalNamespace={
                account.kind === "namespace" && sections.length === 0
                  ? account
                  : undefined
              }
            />
          }
        >
          {coreSection ? (
            <SettingsPage
              key={coreSection}
              section={coreSection}
              notify={notify}
              readerId={account.readerId}
            />
          ) : (
            <SlotPlaceholder name="settingsNavItems" layout="block" />
          )}
        </SettingsLayout>
      )}
    </SettingsScene>
  );
}

function PhoneRow({
  label,
  icon,
  leading,
  summary,
  value,
  onClick,
}: {
  label: string;
  icon?: LucideIcon;
  leading?: ReactNode;
  summary?: ReactNode;
  value?: ReactNode;
  onClick: MouseEventHandler<HTMLButtonElement>;
}) {
  return (
    <SettingsPhoneRow
      leading={leading ?? (icon && <Icon icon={icon} />)}
      label={label}
      summary={summary}
      value={value}
      onClick={onClick}
    />
  );
}

type PhoneHandoffEntry = {
  id: SettingsNavSection;
  label: string;
  icon: LucideIcon;
  message: string;
};

const personHandoffs: readonly PhoneHandoffEntry[] = [
  {
    id: "tokens",
    label: titles.tokens,
    icon: KeyRound,
    message: "Open Tokens in Settings on a computer.",
  },
  {
    id: "webhooks",
    label: titles.webhooks,
    icon: Webhook,
    message: "Open Webhooks in Settings on a computer.",
  },
];

const namespaceHandoffs: readonly PhoneHandoffEntry[] = [
  {
    id: "audit-log",
    label: titles["audit-log"],
    icon: List,
    message: "Open the audit log on a computer.",
  },
  {
    id: "agents",
    label: titles.agents,
    icon: Bot,
    message: "Manage agents on a computer.",
  },
];

function PhoneHandoff({
  message,
  backLabel,
  closePage,
}: {
  message: string;
  backLabel: string;
  closePage: Parameters<NonNullable<SettingsPhonePage["renderChildren"]>>[0];
}) {
  const panel = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const wrapper = panel.current;
    const body = wrapper?.parentElement;
    if (!wrapper || !body) return;

    const observer = new ResizeObserver(([entry]) => {
      const height = entry?.contentBoxSize[0]?.blockSize;
      if (height !== undefined)
        wrapper.style.minBlockSize = `${String(height)}px`;
    });
    observer.observe(body);
    return () => {
      observer.disconnect();
    };
  }, []);

  return (
    <div ref={panel} className={styles.phoneHandoff}>
      <SettingsHandoff
        icon={Monitor}
        message={message}
        backLabel={backLabel}
        onBack={closePage}
      />
    </div>
  );
}

function handoffPages(
  entries: readonly PhoneHandoffEntry[],
  backLabel: string,
): Record<string, SettingsPhonePage> {
  return Object.fromEntries(
    entries.map(({ id, message }) => [
      id,
      {
        title: titles[id],
        renderChildren: (closePage) => (
          <PhoneHandoff
            message={message}
            backLabel={backLabel}
            closePage={closePage}
          />
        ),
      },
    ]),
  );
}

function HandoffRows({
  entries,
  onOpen,
}: {
  entries: readonly PhoneHandoffEntry[];
  onOpen: (id: string, event: MouseEvent<HTMLButtonElement>) => void;
}) {
  return entries.map(({ id, label, icon }) => (
    <PhoneRow
      key={id}
      label={label}
      icon={icon}
      onClick={(event) => {
        onOpen(id, event);
      }}
    />
  ));
}

function MePhone({
  notify,
  sections,
  worst,
}: {
  notify: Notify;
  sections: readonly SettingsNavSection[];
  worst: boolean;
}) {
  const security = useSecurityExample();
  const handoffs = personHandoffs.filter(({ id }) => sections.includes(id));
  const person = worst ? world.worstCase.long : world.me;
  const open = (label: string) => () => {
    notify(`Opens ${label}.`);
  };
  return (
    <SettingsPhoneLayout
      backLabel="Me"
      className={styles.localLayout}
      pages={{
        ...handoffPages(handoffs, "Back to Me"),
        security: {
          title: "Sign-in & security",
          children: (
            <SecuritySettings phone notify={notify} example={security} />
          ),
        },
      }}
    >
      {(openPage) => (
        <>
          <SettingsTray heading="Settings" icon={Settings} tight>
            <PhoneRow
              label="Profile"
              leading={
                <PersonAvatar name={person.name} initial={person.initial} />
              }
              summary={
                <bdi>
                  {person.email.split(/(?<=[@.\-])/u).map((part, index) => (
                    <Fragment key={index}>
                      {index > 0 && <wbr />}
                      {part}
                    </Fragment>
                  ))}
                </bdi>
              }
              onClick={open("Profile")}
            />
            <PhoneRow
              label="My agents"
              icon={Bot}
              value={<Mono>2</Mono>}
              onClick={open("My agents")}
            />
            <PhoneRow
              label="Notifications"
              icon={Bell}
              summary="Waiting on you · digest 8:00"
              onClick={open("Notifications")}
            />
            <PhoneRow
              label="Appearance"
              icon={SunMoon}
              value="Auto"
              onClick={open("Appearance")}
            />
            <PhoneRow
              label="Where you're signed in"
              icon={Monitor}
              value={<Mono>{security.signedOut ? 1 : 3}</Mono>}
              onClick={(event) => {
                openPage("security", event);
              }}
            />
          </SettingsTray>
          {handoffs.length > 0 && (
            <SettingsTray heading="Developer" icon={KeyRound} tight>
              <HandoffRows entries={handoffs} onOpen={openPage} />
            </SettingsTray>
          )}
          <SettingsTray heading="Help" icon={Info} tight>
            <PhoneRow
              label="Help and shortcuts"
              icon={Info}
              onClick={open("Help and shortcuts")}
            />
          </SettingsTray>
          <Button
            className={styles.signOut}
            leadingIcon={LogOut}
            onClick={open("Sign out")}
          >
            Sign out
          </Button>
        </>
      )}
    </SettingsPhoneLayout>
  );
}

const worstOrg = world.worstCase.org;
const worstMembers = worstOrg.members.toLocaleString("en-US");
const phoneTabs = (inbox: number) => [
  { id: "home", label: "Home", icon: House },
  {
    id: "inbox",
    label: "Inbox",
    icon: Inbox,
    count: inbox || undefined,
    description: inbox ? `${String(inbox)} waiting on you` : undefined,
  },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers },
  { id: "me", label: "Me", icon: User, current: true },
];
function NamespacePhoneShell({
  namespace,
  inbox,
  children,
}: {
  namespace: { name: string; initial: string };
  inbox: number;
  children: ReactNode;
}) {
  return (
    <AppShell
      className={appShellStage.stage}
      areas={[]}
      phoneTabs={phoneTabs(inbox)}
      namespaceMenu={
        <NamespaceMenuStory name={namespace.name} initial={namespace.initial} />
      }
      breadcrumb={null}
      phoneIdentity={() => (
        <div inert>
          <NamespaceMenuStory
            name={namespace.name}
            initial={namespace.initial}
            presentation="sheet"
          />
        </div>
      )}
      search={() => (
        <div inert>
          <IconButton icon={Search} label="Search" />
        </div>
      )}
    >
      {children}
    </AppShell>
  );
}

function OrganizationPhone({
  notify,
  sections,
  worst,
}: {
  notify: Notify;
  sections: readonly SettingsNavSection[];
  worst: boolean;
}) {
  const settingsTitle = `${worst ? worstOrg.name : world.org.name} settings`;
  const handoffs = namespaceHandoffs.filter(({ id }) => sections.includes(id));
  const open = (label: string) => () => {
    notify(`Opens ${label}.`);
  };
  return (
    <SettingsPhoneLayout
      backLabel="Settings"
      className={styles.localLayout}
      title={settingsTitle}
      pages={handoffPages(handoffs, `Back to ${settingsTitle}`)}
    >
      {(openPage) => (
        <>
          <SettingsTray heading="Members" icon={Building2} tight>
            {sections.includes("members") && (
              <>
                <SlotPlaceholder name="membersHeader" layout="block" />
                <PhoneRow
                  label="Members"
                  icon={Users}
                  value={
                    <Mono>{worst ? worstMembers : world.totals.members}</Mono>
                  }
                  onClick={open("Members")}
                />
              </>
            )}
            <HandoffRows entries={handoffs} onOpen={openPage} />
            <PhoneRow
              label="1 request in your Inbox"
              icon={Inbox}
              onClick={open("1 request in your Inbox")}
            />
          </SettingsTray>
          <SettingsLayoutNote icon={Monitor}>
            Role changes, removal, the audit log and Agents: on a computer
          </SettingsLayoutNote>
        </>
      )}
    </SettingsPhoneLayout>
  );
}

function PhoneSettings({
  notify,
  organization = false,
  sections = accountSections[organization ? "namespace" : "person"],
  personalNamespace,
  worst = false,
}: {
  notify: Notify;
  organization?: boolean;
  sections?: readonly SettingsNavSection[];
  personalNamespace?: Pick<SettingsNavAccount, "name" | "initial">;
  worst?: boolean;
}) {
  const content = personalNamespace ? (
    <SettingsPhoneLayout
      backLabel="Me"
      title={`${personalNamespace.name} settings`}
      className={styles.localLayout}
    >
      {() => <SlotPlaceholder name="settingsNavItems" layout="block" />}
    </SettingsPhoneLayout>
  ) : organization ? (
    <OrganizationPhone notify={notify} sections={sections} worst={worst} />
  ) : (
    <MePhone notify={notify} sections={sections} worst={worst} />
  );
  const phoneNamespace =
    personalNamespace ?? (organization && worst ? worstOrg : undefined);
  return (
    <div className={styles.phoneFrame}>
      {phoneNamespace ? (
        <NamespacePhoneShell
          namespace={phoneNamespace}
          inbox={personalNamespace ? 0 : 1}
        >
          {content}
        </NamespacePhoneShell>
      ) : (
        <PhoneStoryShell tab="Me" inbox={organization ? 1 : 3}>
          {content}
        </PhoneStoryShell>
      )}
    </div>
  );
}

export const Individual: Story = {
  render: () => (
    <DesktopSettings account={accounts.person} entries={serverEntries} />
  ),
};
export const Organization: Story = {
  render: () => <DesktopSettings account={accounts.namespace} />,
};
export const PersonalNamespace: Story = {
  render: () => (
    <DesktopSettings
      account={{
        kind: "namespace",
        name: world.me.personal,
        initial: world.me.initial,
        caption: "Personal namespace",
      }}
      sections={[]}
      entries={serverEntries}
      initialSection="server-entry"
    />
  ),
};
export const Member: Story = {
  render: () => (
    <DesktopSettings
      account={{
        ...accounts.namespace,
        caption: "You're a member",
        readerId: "elena",
      }}
      sections={["members"]}
    />
  ),
};
export const AuditLog: Story = {
  render: () => (
    <DesktopSettings account={accounts.namespace} initialSection="audit-log" />
  ),
};

export const Phone: Story = {
  globals: phoneViewport,
  render: () => (
    <SettingsScene>
      {(notify) => <PhoneSettings notify={notify} />}
    </SettingsScene>
  ),
};

export const PhoneOrganization: Story = {
  ...Phone,
  render: () => (
    <SettingsScene>
      {(notify) => <PhoneSettings notify={notify} organization />}
    </SettingsScene>
  ),
};

export const PhoneDrillDown: Story = {
  ...Phone,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: /Where you're signed in/ }),
    );
  },
};

export const WorstCase: Story = {
  ...Phone,
  render: () => (
    <SettingsScene>
      {(notify) => <PhoneSettings notify={notify} worst />}
    </SettingsScene>
  ),
};

export const WorstCaseOrganization: Story = {
  ...Phone,
  render: () => (
    <SettingsScene>
      {(notify) => <PhoneSettings notify={notify} organization worst />}
    </SettingsScene>
  ),
};
