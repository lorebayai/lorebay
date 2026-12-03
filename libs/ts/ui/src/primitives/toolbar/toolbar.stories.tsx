import type { Meta, StoryObj } from "@storybook/react-vite";
import { userEvent, within } from "storybook/test";
import { MarkdownToolbar } from "./index";
import { MarkdownToolbarExample } from "./toolbar.story-fixture";
import styles from "./toolbar-stories.module.css";

const meta = {
  title: "Primitives/Toolbar",
  component: MarkdownToolbar,
  tags: ["autodocs"],
} satisfies Meta;

export default meta;
type Story = StoryObj;

export const Persistent: Story = { render: () => <MarkdownToolbarExample /> };
export const FormatsOn: Story = {
  render: () => <MarkdownToolbarExample formatsOn />,
};
export const Narrow: Story = {
  render: () => <MarkdownToolbarExample narrow />,
};
export const MoreFormats: Story = {
  render: () => <MarkdownToolbarExample narrow />,
  play: async ({ canvasElement }) => {
    const button = await within(canvasElement).findByRole("button", {
      name: "More formats",
    });
    await userEvent.click(button);
  },
};
export const Preview: Story = {
  render: () => <MarkdownToolbarExample />,
  play: async ({ canvasElement }) => {
    const button = await within(canvasElement).findByRole("button", {
      name: "Preview",
    });
    await userEvent.click(button);
  },
};
export const OnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <div className={styles.phoneSpecimen}>
      <MarkdownToolbarExample phone />
    </div>
  ),
};
export const WorstCase: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <MarkdownToolbarExample
      narrow
      initialValue={`## Rückerstattungen für Müller GmbH und Partner
\nWhen Harbor asks for approval, keep the original order number and each shipment's refund total.
\n- Référence d’autorisation et justificatif d’achat
- A supervised refund above the partner's threshold must wait for a person.
\n[Read the full returns policy](https://rowanfield.example/returns/supervised-refunds-across-all-orders/crew-launch-agreement-2026)`}
    />
  ),
};
