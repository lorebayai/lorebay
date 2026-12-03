import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  FileText,
  House,
  MessageSquareText,
  Settings,
  Users,
} from "lucide-react";
import { PageHeader } from "../../../patterns/page-header";
import { Button } from "../../../primitives/button";
import { MenuItem, MenuSeparator } from "../../../primitives/menu";
import { InboxExample } from "../../notifications/inbox-panel/inbox-panel.stories";
import { NamespaceMenuStory } from "../app-shell/namespace-menu-story";
import { Sidebar, type SidebarProps } from "../sidebar";
import { SidebarItem } from "../sidebar-item";
import { UserMenu } from "../user-menu";
import { userMenuLabels } from "../user-menu/user-menu.examples";
import { TopBar, type TopBarProps } from "./top-bar";
import styles from "./top-bar.module.css";

function WorkspaceSidebar({ layout }: { layout: SidebarProps["layout"] }) {
  return (
    <Sidebar
      layout={layout}
      aria-label="Main navigation"
      home={<a href="#home" />}
    >
      <SidebarItem icon={House} href="#home">
        Home
      </SidebarItem>
      <SidebarItem icon={FileText} href="#pages" current>
        Pages
      </SidebarItem>
      <SidebarItem icon={MessageSquareText} href="#reviews">
        Reviews
      </SidebarItem>
      <SidebarItem icon={Users} href="#members">
        Members
      </SidebarItem>
      <SidebarItem icon={Settings} href="#settings">
        Settings
      </SidebarItem>
    </Sidebar>
  );
}

function WorkspaceShell({ start, end, ...props }: TopBarProps) {
  return (
    <div className={styles.shell}>
      <WorkspaceSidebar layout="auto" />
      <div className={styles.workspace}>
        <TopBar
          {...props}
          navigation={<WorkspaceSidebar layout="full" />}
          navigationLabel="Open navigation"
          start={start ?? <NamespaceMenuStory name="Rowanfield" initial="R" />}
          end={
            end ?? (
              <>
                <InboxExample
                  bell={{ label: "Notifications, 3 unseen", unseenCount: 3 }}
                />
                <UserMenu
                  labels={userMenuLabels}
                  label="MC account menu"
                  name="Elena Ortiz"
                  email="elena.ortiz@rowanfield.example"
                  initials="MC"
                >
                  <MenuItem value="account">Settings</MenuItem>
                  <MenuItem value="notifications">Email notifications</MenuItem>
                  <MenuSeparator />
                  <MenuItem value="sign-out">Sign out</MenuItem>
                </UserMenu>
              </>
            )
          }
        />
        <main className={styles.page} id="pages">
          <PageHeader
            title="Pages"
            description="Shared knowledge for Rowanfield."
            actions={<Button variant="primary">New page</Button>}
          />
        </main>
      </div>
    </div>
  );
}

const meta = {
  title: "Blocks/Shell/TopBar",
  component: TopBar,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof TopBar>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  args: {
    start: "Pages",
    end: <Button variant="secondary">Page settings</Button>,
  },
};

export const WithSidebar: Story = {
  render: (args) => <WorkspaceShell {...args} />,
};

export const WithSidebarOnTablet: Story = {
  ...WithSidebar,
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};

export const WithSidebarOnPhone: Story = {
  ...WithSidebar,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NavigationOpenOnPhone: Story = {
  ...WithSidebarOnPhone,
  args: { defaultNavigationOpen: true },
};

export const LongContent: Story = {
  args: {
    start: "Email notifications for Elena Ortiz at Rowanfield",
    end: <Button variant="secondary">Reset notification preferences</Button>,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
