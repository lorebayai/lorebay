import {
  Bot,
  ChevronRight,
  KeyRound,
  List,
  Mail,
  SunMoon,
  UserRound,
  Users,
  Webhook,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { sampleProviders } from "../../blocks/auth/oauth-buttons/oauth-buttons.examples";
import type { SettingsNavSection } from "../../blocks/settings/settings-nav";
import { Icon } from "../../icon";
import { SettingsLayoutNote } from "../../patterns/settings-layout";
import { SettingsRow } from "../../patterns/settings-row";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Link } from "../../primitives/link";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import { SlotPlaceholder } from "../../primitives/slot-placeholder";
import {
  SignInMethods,
  type SignInMethodsState,
} from "../account/provider-mark";
import { AgentMark } from "../shared/agent-mark";
import { member, space, world } from "../story-data/world";
import {
  BrowserSettings,
  Mono,
  NotificationSettings,
  OpenButton,
  SettingsTray,
  TwoStepSignIn,
  type Notify,
} from "./settings-row-states";
import styles from "./settings-layout-stories.module.css";

export const titles = {
  profile: "Profile",
  "sign-in-and-security": "Sign-in & security",
  notifications: "Notifications",
  appearance: "Appearance",
  tokens: "Tokens",
  webhooks: "Webhooks",
  members: "Members",
  "audit-log": "Audit log",
  agents: "Agents",
} satisfies Record<SettingsNavSection, string>;

const tokens = world.tokens.map(({ space: id, ...token }) => {
  const tokenSpace = id && space(id)?.name;
  return {
    ...token,
    organization: tokenSpace
      ? `${world.org.name} · ${tokenSpace}`
      : world.org.name,
  };
});

export const descriptions: Partial<Record<SettingsNavSection, string>> = {
  notifications: "These apply in every organization.",
  tokens:
    "A token lets a script act as you in one organization, your personal account or one space.",
};

export function PersonAvatar({
  name,
  initial,
}: {
  name: string;
  initial: string;
}) {
  return (
    <Avatar aria-hidden="true" size="sm">
      <AvatarFallback data-person={name}>{initial}</AvatarFallback>
    </Avatar>
  );
}

function OpenLink({
  children,
  opens,
  notify,
}: {
  children: string;
  opens: string;
  notify: Notify;
}) {
  return (
    <Link
      render={<button type="button" />}
      className={styles.openLink}
      onClick={() => {
        notify(`Opens ${opens}.`);
      }}
    >
      {children} <Icon icon={ChevronRight} />
    </Link>
  );
}

export function useSecurityExample() {
  const [methods, setMethods] = useState<SignInMethodsState>(
    world.signIn.methods,
  );
  const [recentSignIn, setRecentSignIn] = useState(false);
  const [signedOut, setSignedOut] = useState(false);
  return {
    methods,
    setMethods,
    recentSignIn,
    setRecentSignIn,
    signedOut,
    setSignedOut,
  };
}

type SecurityExample = ReturnType<typeof useSecurityExample>;

function WaysToSignIn({
  phone,
  notify,
  example: { methods, setMethods, recentSignIn, setRecentSignIn },
}: {
  phone: boolean;
  notify: Notify;
  example: SecurityExample;
}) {
  return (
    <SettingsTray
      heading="Ways to sign in"
      icon={KeyRound}
      description={phone ? undefined : "Any one of these signs you in."}
    >
      <SignInMethods
        providers={sampleProviders}
        methods={methods}
        recentSignIn={recentSignIn}
        lastSignIn={world.signIn.last}
        variant={phone ? "stacked" : undefined}
        onPassword={() => {
          notify("Opens Change password.");
        }}
        onReauthenticate={(_, signal) =>
          new Promise((resolve) => {
            const abort = () => {
              window.clearTimeout(timer);
              resolve(false);
            };
            const timer = window.setTimeout(() => {
              signal.removeEventListener("abort", abort);
              setRecentSignIn(true);
              resolve(true);
            }, 600);
            signal.addEventListener("abort", abort, { once: true });
          })
        }
        onChange={({ action, provider }) => {
          if (action === "unlink") {
            setMethods((current) => ({
              ...current,
              linked: { ...current.linked, [provider]: null },
            }));
            return true;
          }
          return new Promise((resolve) => {
            window.setTimeout(() => {
              setMethods((current) => ({
                ...current,
                linked: { ...current.linked, [provider]: world.me.email },
              }));
              resolve(true);
            }, 900);
          });
        }}
      />
    </SettingsTray>
  );
}

export function SecuritySettings({
  phone = false,
  notify,
  example,
}: {
  phone?: boolean;
  notify: Notify;
  example?: SecurityExample;
}) {
  const ownExample = useSecurityExample();
  const security = example ?? ownExample;
  const browsers = (
    <BrowserSettings
      variant={phone ? "stacked" : undefined}
      notify={notify}
      signedOut={security.signedOut}
      onSignOut={() => {
        security.setSignedOut(true);
      }}
    />
  );
  return (
    <>
      {phone && browsers}
      <WaysToSignIn phone={phone} notify={notify} example={security} />
      <TwoStepSignIn
        phone={phone}
        variant={phone ? "stacked" : undefined}
        notify={notify}
      />
      {!phone && (
        <>
          {browsers}
          <SettingsLayoutNote icon={Mail}>
            Security emails are always sent. You can't turn them off.
          </SettingsLayoutNote>
        </>
      )}
    </>
  );
}

function Profile({ notify }: { notify: Notify }) {
  return (
    <>
      <SettingsTray
        heading="Profile"
        icon={UserRound}
        description="How people on this server see you."
      >
        <SettingsRow
          label="Photo"
          value={
            <PersonAvatar name={world.me.name} initial={world.me.initial} />
          }
          action={
            <OpenButton
              opens="Change photo"
              label="Change photo"
              notify={notify}
            >
              Change
            </OpenButton>
          }
        />
        <SettingsRow
          label="Name"
          value={world.me.name}
          action={
            <OpenButton opens="Change name" label="Change name" notify={notify}>
              Change
            </OpenButton>
          }
        />
        <SettingsRow
          label="Username"
          value={<Mono>lorebay.example.com/{world.me.personal}</Mono>}
          hint="Old links stop working once it changes, and someone else can take the old username only once the change finishes. Your tokens, webhooks, and agents at the new address keep working."
          action={
            <OpenButton
              opens="Change username"
              label="Change username"
              notify={notify}
            >
              Change
            </OpenButton>
          }
        />
        <SettingsRow
          label="Email"
          value={world.me.email}
          hint="A link goes to the new address to confirm."
          action={
            <OpenButton
              opens="Change email"
              label="Change email"
              notify={notify}
            >
              Change
            </OpenButton>
          }
        />
        <SettingsRow
          label="Time zone"
          value="America/New_York"
          hint="For due times and emails"
          action={
            <OpenButton
              opens="Change time zone"
              label="Change time zone"
              notify={notify}
            >
              Change
            </OpenButton>
          }
        />
      </SettingsTray>
      <OpenLink opens="Export my spaces" notify={notify}>
        Export my spaces
      </OpenLink>
    </>
  );
}

const appearance = [
  {
    label: "Theme",
    selected: "Match my device",
    options: ["Light", "Dark", "Match my device"],
  },
  {
    label: "Motion",
    selected: "Match my device",
    options: ["Match my device", "Less motion"],
  },
  { label: "Text size", selected: "Standard", options: ["Standard", "Larger"] },
];

function Appearance() {
  return (
    <SettingsTray heading="Appearance" icon={SunMoon}>
      {appearance.map(({ label, selected, options }) => (
        <SettingsRow
          key={label}
          label={label}
          value={
            <SegmentedControl
              aria-label={label}
              defaultValue={selected}
              className={styles.appearanceControl}
            >
              {options.map((option) => (
                <SegmentedControlItem key={option} value={option}>
                  {option}
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
          }
        />
      ))}
    </SettingsTray>
  );
}

function Tokens({ notify }: { notify: Notify }) {
  return (
    <SettingsTray
      heading={`Tokens · ${String(tokens.length)}`}
      icon={KeyRound}
      actions={
        <OpenButton size="sm" notify={notify}>
          New token
        </OpenButton>
      }
      footer={
        <>
          <span>
            Agents don't use personal tokens; each agent signs in as itself.
          </span>
          <OpenLink opens="My agents" notify={notify}>
            My agents
          </OpenLink>
        </>
      }
    >
      {tokens.map(({ name, organization, scope, expires, used }) => (
        <SettingsRow
          key={name}
          label={<Mono>{name}</Mono>}
          value={`${organization} · ${scope} · expires ${expires}`}
          hint={`Last used ${used}`}
          action={
            <OpenButton
              opens={`Revoke ${name}`}
              label={`Revoke ${name}`}
              notify={notify}
            >
              Revoke
            </OpenButton>
          }
        />
      ))}
    </SettingsTray>
  );
}

const shownMembers = ["jordan", "alex", "elena", "miles"].map((id) =>
  member(id),
);

function Members({ notify, readerId }: { notify: Notify; readerId?: string }) {
  const count = String(world.totals.members);
  return (
    <SettingsTray
      heading={`Members · ${count}`}
      icon={Users}
      footer={
        <OpenLink
          opens="Members"
          notify={notify}
        >{`See all ${count}`}</OpenLink>
      }
    >
      <SlotPlaceholder name="membersHeader" layout="block" />
      {shownMembers.map(
        (person) =>
          person && (
            <SettingsRow
              key={person.id}
              leading={
                <PersonAvatar name={person.name} initial={person.initial} />
              }
              label={
                person.id === readerId ? `${person.name} (you)` : person.name
              }
              value={person.role}
              action={<SlotPlaceholder name="memberRowEnd" />}
            />
          ),
      )}
      <SlotPlaceholder name="membersFooter" layout="block" />
    </SettingsTray>
  );
}

function AuditLog({ notify }: { notify: Notify }) {
  return (
    <SettingsTray heading="Audit record" icon={List}>
      <SettingsRow
        label="Audit log"
        value="Changes to Rowanfield"
        action={<OpenButton notify={notify}>Open the audit log</OpenButton>}
      />
    </SettingsTray>
  );
}

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export function SettingsPage({
  section,
  notify,
  readerId,
}: {
  section: SettingsNavSection;
  notify: Notify;
  readerId?: string;
}): ReactNode {
  switch (section) {
    case "sign-in-and-security":
      return <SecuritySettings notify={notify} />;
    case "profile":
      return <Profile notify={notify} />;
    case "notifications":
      return <NotificationSettings />;
    case "appearance":
      return <Appearance />;
    case "tokens":
      return <Tokens notify={notify} />;
    case "webhooks":
      return (
        <SettingsTray heading="Webhooks" icon={Webhook}>
          <SettingsRow
            empty
            value="No webhooks yet. A webhook tells your own tools when something changes."
            action={<OpenButton notify={notify}>New webhook</OpenButton>}
          />
        </SettingsTray>
      );
    case "members":
      return <Members notify={notify} readerId={readerId} />;
    case "audit-log":
      return <AuditLog notify={notify} />;
    case "agents":
      return (
        <SettingsTray
          heading={`Agents · ${String(world.agents.length)}`}
          icon={Bot}
        >
          {world.agents.map(({ id, name, harness, sponsor, space, tint }) => (
            <SettingsRow
              key={id}
              label={
                <AgentMark
                  name={name}
                  harness={harness}
                  tone={agentTones[tint]}
                />
              }
              value={`${sponsor} · ${world.spaces.find((item) => item.id === space)?.name ?? space}`}
            />
          ))}
        </SettingsTray>
      );
  }
}
