import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Archive,
  Bot,
  House,
  Inbox,
  Layers,
  LayoutDashboard,
  Newspaper,
  Search,
  Target,
  User,
  Wrench,
} from "lucide-react";
import { useState } from "react";
import { Banner } from "../../../patterns/banner";
import { Breadcrumb } from "../../../patterns/breadcrumb";
import { WidgetFrame } from "../../../patterns/widget-frame";
import { CommandPalette } from "../../../primitives/command-palette";
import { IconButton } from "../../../primitives/icon-button";
import { UserMenu } from "../user-menu";
import { userMenuLabels } from "../user-menu/user-menu.examples";
import { Sidebar } from "../sidebar";
import { SidebarItem } from "../sidebar-item";
import styles from "./app-shell-stories.module.css";
import { NamespaceMenuStory } from "./namespace-menu-story";
import {
  AppShell,
  AppShellBleed,
  AppShellScopeSwitcher,
  AppShellSections,
  type AppShellScope,
} from ".";

const areaItems = [
  { id: "home", label: "Home", icon: House },
  { id: "search", label: "Search", icon: Search },
  {
    id: "inbox",
    label: "Inbox",
    icon: Inbox,
    count: 3,
    description: "Waiting on you",
  },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers },
  { id: "agents", label: "Agents", icon: Bot },
];
const scope = {
  id: "research",
  label: "Customer research",
  icon: Wrench,
  tone: "tint-1",
  count: 1,
} satisfies AppShellScope;

function Example({
  phone = false,
  space = false,
  bleed = false,
  staged = true,
  workspaceFooter = false,
}: {
  phone?: boolean;
  space?: boolean;
  bleed?: boolean;
  staged?: boolean;
  workspaceFooter?: boolean;
}) {
  const [area, setArea] = useState(space ? "spaces" : "home");
  const [open, setOpen] = useState(false);
  const areas = areaItems.map((item) => ({
    ...item,
    current: area === item.id,
    onClick: () => {
      if (item.id === "search") setOpen(true);
      else setArea(item.id);
    },
  }));
  const phoneTabs = [
    ...areas.filter(({ id }) => id !== "search" && id !== "agents"),
    {
      id: "me",
      label: "Me",
      icon: User,
      current: area === "me",
      onClick: () => {
        setArea("me");
      },
    },
  ];
  const title = phoneTabs.find(({ id }) => id === area)?.label ?? "Agents";
  const isScope = area === "spaces";
  const switcher = (compact: boolean) => (
    <AppShellScopeSwitcher
      current={scope}
      scopes={[scope]}
      label={`${scope.label}: switch space`}
      parentLabel="Rowanfield"
      groupLabel="Your spaces"
      allLabel="All spaces"
      createLabel="Create a space"
      onCreate={() => undefined}
      compact={compact}
      onSelect={() => {
        setArea("spaces");
      }}
      onAll={() => {
        setArea("spaces");
      }}
    />
  );

  return (
    <div
      className={staged ? styles.specimen : undefined}
      data-width={phone ? "phone" : undefined}
    >
      <AppShell
        className={staged ? styles.stage : undefined}
        scrollPhoneWorkspace={workspaceFooter}
        phoneWorkspaceFooter={
          workspaceFooter ? (
            <Banner
              tone="neutral"
              placement="page-edge"
              icon={Inbox}
              titleElement="span"
              title="A request is waiting."
            />
          ) : undefined
        }
        areas={areas}
        phoneTabs={phoneTabs}
        namespaceMenu={<NamespaceMenuStory name="Rowanfield" initial="R" />}
        account={
          <UserMenu
            labels={userMenuLabels}
            label="E, Elena: your account"
            initials="E"
            name="Elena Ortiz"
            email="elena@rowanfield.example"
            placement="rail"
            railLabel="Elena"
          />
        }
        sidebar={
          isScope ? (
            <Sidebar
              layout="shell"
              aria-label={`${scope.label} sections`}
              header={switcher(false)}
            >
              <SidebarItem icon={LayoutDashboard} href="#overview" current>
                Overview
              </SidebarItem>
              <SidebarItem icon={Target} href="#goals">
                Goals
              </SidebarItem>
            </Sidebar>
          ) : undefined
        }
        breadcrumb={
          <Breadcrumb
            current={isScope ? "Overview" : title}
            ancestors={
              isScope ? [{ label: "Customer research", href: "#research" }] : []
            }
          />
        }
        phoneIdentity={({ compact }) =>
          compact &&
          (isScope ? (
            switcher(true)
          ) : (
            <NamespaceMenuStory
              name="Rowanfield"
              initial="R"
              presentation="sheet"
            />
          ))
        }
        phoneSections={
          isScope && (
            <AppShellSections
              label={`${scope.label} sections`}
              sections={[
                {
                  id: "overview",
                  label: "Overview",
                  href: "#overview",
                  current: true,
                },
                { id: "goals", label: "Goals", href: "#goals" },
              ]}
            />
          )
        }
        search={({ compact }) => (
          <CommandPalette
            open={open}
            onOpenChange={setOpen}
            presentation={compact ? "phone" : "desktop"}
            mode="named"
            placeholder="Search goals, tasks, people and spaces"
            emptyMessage="No matches"
            trigger={
              compact ? <IconButton label="Search" icon={Search} /> : undefined
            }
            recent={[
              {
                id: "research",
                title: "Customer research",
                description: "Space · 12 people, 4 agents",
                icon: Wrench,
              },
            ]}
            onSelect={() => {
              setArea("spaces");
            }}
          />
        )}
      >
        {({ compact }) => (
          <>
            {bleed && (
              <AppShellBleed>
                <Banner
                  tone="neutral"
                  placement="page-edge"
                  icon={Archive}
                  titleElement="span"
                  title="Ops is archived · Nov 2."
                />
              </AppShellBleed>
            )}
            <div
              className={styles.hero}
              data-space-tab-heading={isScope ? "" : undefined}
            >
              <h1>
                {area === "home"
                  ? "Hello, Elena"
                  : isScope
                    ? "Customer research"
                    : title}
              </h1>
            </div>
            <WidgetFrame
              title={isScope ? "Goals" : "Waiting on you"}
              icon={isScope ? Target : Inbox}
              size={compact ? "phone" : "M"}
              headingLevel={2}
            >
              <p>
                {isScope
                  ? "Q4 customer stories"
                  : "Refund order #4821 in full?"}
              </p>
            </WidgetFrame>
          </>
        )}
      </AppShell>
    </div>
  );
}

const meta = {
  tags: ["rtl"],
  title: "Blocks/Shell/AppShell",
  component: Example,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Example>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Home: Story = {};
export const Scoped: Story = { args: { space: true } };
export const Phone: Story = { args: { phone: true, space: true } };
export const PhoneFullWidth: Story = {
  args: { phone: true, space: true, bleed: true },
};
export const Screen: Story = { args: { space: true, staged: false } };
export const PhoneScreen: Story = {
  args: { space: true, staged: false },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PinnedPhoneFooter: Story = {
  args: { space: true, staged: false, workspaceFooter: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EnlargedPhoneHeader: Story = {
  ...PinnedPhoneFooter,
  decorators: [
    (Story) => (
      <div className={styles.enlarged}>
        <Story />
      </div>
    ),
  ],
};
