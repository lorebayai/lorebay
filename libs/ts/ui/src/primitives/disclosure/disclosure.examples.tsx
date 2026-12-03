import {
  BookOpen,
  Bot,
  ChevronLeft,
  Folder,
  House,
  Inbox,
  Layers,
  ListChecks,
  Newspaper,
  SlidersHorizontal,
  Target,
  UserRound,
} from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../icon";
import { Avatar, AvatarFallback } from "../avatar";
import { Badge } from "../badge";
import { Card } from "../card";
import { Tray, TrayHeader } from "../tray";
import { Disclosure, DisclosurePanel, DisclosureTrigger } from "./disclosure";
import styles from "./disclosure-stories.module.css";

function DetailRow({ term, children }: { term: string; children: ReactNode }) {
  return (
    <div className={styles.detailRow}>
      <span>{term}</span>
      <b>{children}</b>
    </div>
  );
}

type SettingsExampleProps = {
  space?: string;
  lead?: string;
  defaultOpen?: boolean;
  disabled?: boolean;
  label?: string;
};

export function SettingsExample({
  space = "Customer research",
  lead = "Elena Ortiz",
  defaultOpen,
  disabled,
  label = "Advanced",
}: SettingsExampleProps) {
  return (
    <Tray>
      <TrayHeader
        icon={SlidersHorizontal}
        heading={<h2>{space} settings</h2>}
      />
      <Card className={styles.card}>
        <DetailRow term="Name">{space}</DetailRow>
        <DetailRow term="Space lead">
          <Avatar size="xs" aria-hidden="true">
            <AvatarFallback>{Array.from(lead)[0]}</AvatarFallback>
          </Avatar>
          <span>{lead}</span>
        </DetailRow>
        <Disclosure defaultOpen={defaultOpen} disabled={disabled}>
          <DisclosureTrigger>{label}</DisclosureTrigger>
          <DisclosurePanel>
            <div className={styles.detailGroup}>
              <DetailRow term="Join prompts last">7 days</DetailRow>
              <DetailRow term="Ask a lead before an agent joins">On</DetailRow>
            </div>
          </DisclosurePanel>
        </Disclosure>
      </Card>
    </Tray>
  );
}

const permissions = [
  { name: "Goals", icon: Target },
  { name: "Tasks", icon: ListChecks },
  { name: "Knowledge", icon: BookOpen },
  { name: "Files", icon: Folder },
];

export function PermissionsExample({
  name,
  space,
  mark,
  harness,
}: {
  name: string;
  space: string;
  mark: ReactNode;
  harness?: ReactNode;
}) {
  return (
    <DisclosureStage>
      <Tray>
        <TrayHeader icon={Bot} heading={<h2>Agents in {space}</h2>} />
        <Card className={styles.card}>
          <Disclosure defaultOpen>
            <div className={styles.consentRow}>
              {mark}
              <span className={styles.consentText}>
                <b>
                  {name} can read and write in {space}
                </b>
                <small>{harness}Run by you</small>
              </span>
              <DisclosureTrigger variant="row">What exactly</DisclosureTrigger>
            </div>
            <DisclosurePanel>
              <ul
                className={styles.permissions}
                aria-label={`What ${name} can do`}
              >
                {permissions.map(({ name: permission, icon }) => (
                  <li key={permission}>
                    <Icon icon={icon} />
                    <span>{permission}</span>
                    <span>Read and write</span>
                  </li>
                ))}
              </ul>
            </DisclosurePanel>
          </Disclosure>
        </Card>
      </Tray>
    </DisclosureStage>
  );
}

export function DisclosureStage({ children }: { children: ReactNode }) {
  return <main className={styles.stage}>{children}</main>;
}

const tabs = [
  { name: "Home", icon: House },
  { name: "Inbox", icon: Inbox },
  { name: "Feed", icon: Newspaper },
  { name: "Spaces", icon: Layers },
  { name: "Me", icon: UserRound },
];

export function PhoneSettingsExample({
  space = "Customer research",
  ...props
}: SettingsExampleProps) {
  return (
    <main className={styles.phone}>
      <header className={styles.phoneHeader}>
        <span className={styles.back} aria-hidden="true">
          <Icon icon={ChevronLeft} />
          <span>{space}</span>
        </span>
        <h1>Settings</h1>
      </header>
      <div className={styles.phoneBody}>
        <SettingsExample space={space} defaultOpen {...props} />
      </div>
      <div className={styles.tabs} aria-hidden="true">
        {tabs.map(({ name, icon }) => (
          <span
            className={styles.tab}
            key={name}
            data-current={name === "Spaces" || undefined}
          >
            <Icon icon={icon} size="md" />
            {name}
            {name === "Inbox" && (
              <Badge count={3} placement="phone" size="sm" />
            )}
          </span>
        ))}
      </div>
    </main>
  );
}
