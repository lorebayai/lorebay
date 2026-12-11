import {
  ChevronLeft,
  Coins,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
  Tag,
  User,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import type { ReactNode } from "react";
import {
  AppShell,
  AppShellScopeSwitcher,
  AppShellSections,
  type AppShellScope,
} from "../../blocks/shell/app-shell";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import { NamespaceMenuStory } from "../../blocks/shell/app-shell/namespace-menu-story";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import { cx } from "../../styles/cx";
import styles from "./phone-story-shell.module.css";
import { world } from "./world";

const tabs = [
  { id: "Home", icon: House },
  { id: "Inbox", icon: Inbox },
  { id: "Feed", icon: Newspaper },
  { id: "Spaces", icon: Layers },
  { id: "Me", icon: User },
] as const;
const sections = [
  "Overview",
  "Goals",
  "Tasks",
  "Knowledge",
  "Files",
  "Feed",
] as const;
const icons: Partial<Record<string, LucideIcon>> = {
  wrench: Wrench,
  coins: Coins,
  tag: Tag,
};
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const scopes: AppShellScope[] = world.spaces.map(
  ({ id, name, icon, tint }) => ({
    id,
    label: name,
    icon: icons[icon] ?? Layers,
    tone: tones[tint],
  }),
);

interface PhoneStoryShellProps {
  space?: (typeof world.spaces)[number]["id"];
  section?: (typeof sections)[number];
  tab?: (typeof tabs)[number]["id"];
  inbox?: number;
  push?: { back: string; title: string; onBack?: () => void };
  covered?: boolean;
  children: ReactNode;
}

export function PhoneStoryShell({
  space,
  section = "Overview",
  tab = space ? "Spaces" : "Home",
  inbox = 3,
  push,
  covered = false,
  children,
}: PhoneStoryShellProps) {
  const scope = scopes.find(({ id }) => id === space);
  const phoneTabs = tabs.map(({ id, icon }) => ({
    id,
    label: id,
    icon,
    current: id === tab,
    count: id === "Inbox" ? inbox : undefined,
    description:
      id === "Inbox" && Number.isInteger(inbox) && inbox > 0
        ? "Waiting on you"
        : undefined,
  }));

  return (
    <AppShell
      className={cx(
        appShellStage.stage,
        styles.shell,
        covered && styles.covered,
      )}
      areas={[]}
      namespaceMenu={
        <div inert>
          <NamespaceMenuStory
            name={world.org.name}
            initial={world.org.initial}
          />
        </div>
      }
      phoneTabs={phoneTabs}
      breadcrumb={null}
      phoneIdentity={() =>
        push ? (
          <h1 className={styles.title}>{push.title}</h1>
        ) : (
          <div inert>
            {scope ? (
              <AppShellScopeSwitcher
                scopes={scopes}
                current={scope}
                label="Switch space"
                parentLabel={world.org.name}
                groupLabel="Your spaces"
                allLabel="All spaces"
                createLabel="Create a space"
                onCreate={() => undefined}
                onSelect={() => undefined}
                onAll={() => undefined}
                compact
              />
            ) : (
              <NamespaceMenuStory
                name={world.org.name}
                initial={world.org.initial}
                presentation="sheet"
              />
            )}
          </div>
        )
      }
      phoneSections={
        scope && !push ? (
          <AppShellSections
            label={`${scope.label} sections`}
            sections={sections.map((label) => ({
              id: label,
              label,
              current: label === section,
            }))}
          />
        ) : undefined
      }
      back={
        push && (
          <span inert={!push.onBack}>
            <Button
              variant="ghost"
              className={styles.back}
              leadingIcon={ChevronLeft}
              onClick={push.onBack}
            >
              {push.back}
            </Button>
          </span>
        )
      }
      search={() =>
        !push && (
          <div inert>
            <IconButton icon={Search} label="Search" />
          </div>
        )
      }
    >
      {children}
    </AppShell>
  );
}
