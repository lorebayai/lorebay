import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { SiteHeader, SiteHeaderLink } from "./site-header";

const meta = {
  title: "Marketing/SiteHeader",
  component: SiteHeader,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    home: <a href="#home" />,
    navigationLabel: "Main",
    menuLabel: "Menu",
    children: (
      <>
        <SiteHeaderLink href="#setup">Setup guide</SiteHeaderLink>
        <SiteHeaderLink href="#questions">Questions</SiteHeaderLink>
      </>
    ),
    actions: <Button variant="ghost">Sign in</Button>,
    mainAction: <Button variant="primary">Get started</Button>,
  },
} satisfies Meta<typeof SiteHeader>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const CurrentPage: Story = {
  args: {
    children: (
      <>
        <SiteHeaderLink href="#setup" current>
          Setup guide
        </SiteHeaderLink>
        <SiteHeaderLink href="#questions">Questions</SiteHeaderLink>
      </>
    ),
  },
};

export const LongContent: Story = {
  args: {
    children: (
      <>
        <SiteHeaderLink href="#setup">
          Setup guide for teams and organizations
        </SiteHeaderLink>
        <SiteHeaderLink href="#namespaces">
          Compare personal and organization namespaces
        </SiteHeaderLink>
        <SiteHeaderLink href="#questions">
          Questions about roles and agents
        </SiteHeaderLink>
        <SiteHeaderLink href="#usage">
          Storage limits and goal budgets
        </SiteHeaderLink>
        <SiteHeaderLink href="#support">
          Get help with your Lorebay account
        </SiteHeaderLink>
      </>
    ),
  },
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};

export const OnTablet: Story = {
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MenuOpenOnPhone: Story = {
  ...OnPhone,
  args: { defaultNavigationOpen: true },
};

export const OnPhoneLandscape: Story = {
  globals: { viewport: { value: "phoneLandscape", isRotated: false } },
};
