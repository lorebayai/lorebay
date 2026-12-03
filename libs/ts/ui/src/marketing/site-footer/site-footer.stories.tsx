import type { Meta, StoryObj } from "@storybook/react-vite";
import { SiteFooter, SiteFooterGroup, SiteFooterLink } from "./site-footer";

const meta = {
  title: "Marketing/SiteFooter",
  component: SiteFooter,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    home: <a href="#home" />,
    children: (
      <>
        <SiteFooterGroup title="Product">
          <SiteFooterLink href="#setup">Setup guide</SiteFooterLink>
          <SiteFooterLink href="#sign-in">Sign in</SiteFooterLink>
          <SiteFooterLink href="#create-account">Create account</SiteFooterLink>
        </SiteFooterGroup>
        <SiteFooterGroup title="Help">
          <SiteFooterLink href="#questions">Questions</SiteFooterLink>
          <SiteFooterLink href="#support">Contact support</SiteFooterLink>
        </SiteFooterGroup>
        <SiteFooterGroup title="Legal">
          <SiteFooterLink href="#privacy">Privacy</SiteFooterLink>
          <SiteFooterLink href="#terms">Terms</SiteFooterLink>
        </SiteFooterGroup>
      </>
    ),
    legal: "© 2026 Lorebay",
  },
} satisfies Meta<typeof SiteFooter>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const WithTagline: Story = {
  args: { tagline: "Made for teams." },
};

export const LongContent: Story = {
  args: {
    children: (
      <>
        <SiteFooterGroup title="Lorebay for people and organizations">
          <SiteFooterLink href="#namespaces">
            Compare personal and organization namespaces
          </SiteFooterLink>
          <SiteFooterLink href="#create-account">
            Create your Lorebay account
          </SiteFooterLink>
        </SiteFooterGroup>
        <SiteFooterGroup title="Help with your Lorebay account">
          <SiteFooterLink href="#questions">
            Questions about usage and limits
          </SiteFooterLink>
          <SiteFooterLink href="#support">
            Contact support about your account
          </SiteFooterLink>
        </SiteFooterGroup>
        <SiteFooterGroup title="Privacy and terms of service">
          <SiteFooterLink href="#privacy">
            Read the privacy policy
          </SiteFooterLink>
          <SiteFooterLink href="#terms">
            Read the terms of service
          </SiteFooterLink>
        </SiteFooterGroup>
      </>
    ),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnTablet: Story = {
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};
