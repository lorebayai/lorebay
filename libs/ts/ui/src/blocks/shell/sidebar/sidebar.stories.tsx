import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  FileText,
  House,
  MessageSquareText,
  Settings,
  Users,
} from "lucide-react";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { SidebarItem } from "../sidebar-item";
import { Sidebar } from "./sidebar";

function NavigationItems({ reviews = "Reviews" }: { reviews?: string }) {
  return (
    <>
      <SidebarItem icon={House} href="#home">
        Home
      </SidebarItem>
      <SidebarItem icon={FileText} href="#pages" current>
        Pages
      </SidebarItem>
      <SidebarItem icon={MessageSquareText} href="#reviews">
        {reviews}
      </SidebarItem>
      <SidebarItem icon={Users} href="#members">
        Members
      </SidebarItem>
      <SidebarItem icon={Settings} href="#settings">
        Settings
      </SidebarItem>
    </>
  );
}

const meta = {
  title: "Blocks/Shell/Sidebar",
  component: Sidebar,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    "aria-label": "Workspace navigation",
    home: <a href="#home" />,
    children: <NavigationItems />,
  },
} satisfies Meta<typeof Sidebar>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const Collapsed: Story = {
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};

export const Full: Story = {
  args: { layout: "full" },
};

export const LongContent: Story = {
  args: {
    layout: "full",
    children: <NavigationItems reviews="Incident reviews and postmortems" />,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SettingsIndex: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <main aria-labelledby="settings-index">
      <VisuallyHidden render={<h1 id="settings-index" />}>
        Organization settings
      </VisuallyHidden>
      <Sidebar {...args} />
    </main>
  ),
  args: {
    layout: "full",
    appearance: "settings-index",
    "aria-label": "Rowanfield settings",
    home: undefined,
    header: <strong>Rowanfield</strong>,
    children: (
      <>
        <SidebarItem icon={Users} href="#members" current>
          Members
        </SidebarItem>
      </>
    ),
  },
};
