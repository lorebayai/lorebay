import type { Meta, StoryObj } from "@storybook/react-vite";
import styles from "../../primitives/toolbar/toolbar-stories.module.css";
import { MarkdownToolbarExample } from "../../primitives/toolbar/toolbar.story-fixture";
import { PhoneStoryShell } from "../story-data/phone-story-shell";

const meta = {
  title: "Product/Compositions/Toolbar",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj;

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <div className={styles.phoneFrame}>
      <PhoneStoryShell
        tab="Spaces"
        push={{ back: "Refund policy", title: "Edit" }}
      >
        <MarkdownToolbarExample phone />
      </PhoneStoryShell>
    </div>
  ),
};
