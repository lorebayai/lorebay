import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { Section, SectionHeading } from "../section";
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

export const MenuOpenOnPhoneWithoutMainAction: Story = {
  ...MenuOpenOnPhone,
  args: {
    ...MenuOpenOnPhone.args,
    children: <SiteHeaderLink href="#setup">Setup guide</SiteHeaderLink>,
    mainAction: undefined,
    actions: <Button variant="ghost">Sign in</Button>,
  },
};

export const MenuOpenOnPhoneLongContent: Story = {
  ...MenuOpenOnPhone,
  args: {
    ...MenuOpenOnPhone.args,
    children: (
      <>
        <SiteHeaderLink href="#setup" current>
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
};

export const MenuOpenOnPhoneRightToLeft: Story = {
  ...MenuOpenOnPhone,
  globals: { ...MenuOpenOnPhone.globals, direction: "rtl" },
  parameters: { docs: { story: { inline: false } } },
};

export const AlignedWithSection: Story = {
  globals: { viewport: { value: "laptop", isRotated: false } },
  render: (args) => (
    <>
      <SiteHeader {...args} />
      <main>
        <Section titleId="aligned-section-heading">
          <SectionHeading
            id="aligned-section-heading"
            level={1}
            eyebrow="Lorebay for teams"
            title="Shared knowledge for your whole org"
            description="Every teammate and agent reads the same pages, goals and decisions."
          />
        </Section>
      </main>
    </>
  ),
};

export const AlignedWithSectionRightToLeft: Story = {
  ...AlignedWithSection,
  globals: { ...AlignedWithSection.globals, direction: "rtl" },
  parameters: { docs: { story: { inline: false } } },
};

export const OnPhoneLandscape: Story = {
  globals: { viewport: { value: "phoneLandscape", isRotated: false } },
};
