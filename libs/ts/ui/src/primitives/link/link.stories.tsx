import type { Meta, StoryObj } from "@storybook/react-vite";
import { ExternalLink } from "lucide-react";
import { Icon } from "../../icon";
import { VisuallyHidden } from "../visually-hidden";
import { Link } from "./link";
import styles from "./link-stories.module.css";

const meta = {
  title: "Primitives/Link",
  component: Link,
  tags: ["autodocs"],
  args: { href: "#deploy-checklist", children: "Crew release checklist" },
} satisfies Meta<typeof Link>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Interface: Story = {};
export const Ink: Story = {
  args: { variant: "ink" },
  render: (args) => (
    <main>
      <VisuallyHidden render={<h1 />}>Ink link</VisuallyHidden>
      <Link {...args} />
    </main>
  ),
};
export const Prose: Story = { args: { variant: "prose" } };
export const Inline: Story = {
  args: { variant: "inline", children: "the vendor's data terms ›" },
  render: (args) => (
    <main>
      <VisuallyHidden render={<h1 />}>Inline link</VisuallyHidden>
      <p>
        See <Link {...args} /> for details.
      </p>
    </main>
  ),
};
export const InlineOnPhone: Story = {
  ...Inline,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const External: Story = {
  args: {
    href: "https://lorebay.example.com",
    target: "_blank",
    rel: "noreferrer",
    children: (
      <span className={styles.external}>
        Crew release checklist
        <Icon icon={ExternalLink} />
        <VisuallyHidden> (opens in a new tab)</VisuallyHidden>
      </span>
    ),
  },
};
export const Disabled: Story = {
  args: { href: undefined, "aria-disabled": true },
};
export const LongContent: Story = {
  args: {
    children:
      "Crew setup for dispatchers at Rowanfield: Crew release checklist",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const QuietRowAction: Story = {
  args: { variant: "quiet", children: "Edit" },
  render: (args) => (
    <Link {...args} href={undefined} render={<button type="button" />} />
  ),
};

export const LongQuietRowAction: Story = {
  ...QuietRowAction,
  args: { variant: "quiet", children: "Изменить настройки организации" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DisabledQuietRowAction: Story = {
  ...QuietRowAction,
  args: {
    variant: "quiet",
    children: "Edit",
    "aria-disabled": true,
  },
};

export const Place: Story = {
  ...Ink,
  args: { variant: "place" },
  tags: ["rtl"],
};

export const Action: Story = {
  ...QuietRowAction,
  args: { variant: "action", children: "Edit" },
  tags: ["rtl"],
};

export const ActionOnPhone: Story = {
  ...Action,
  args: { variant: "action", children: "Edit the team’s account settings" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DisabledAction: Story = {
  ...Action,
  args: { variant: "action", children: "Edit", "aria-disabled": true },
};
