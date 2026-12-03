import type { Meta, StoryObj } from "@storybook/react-vite";
import { Separator } from "./separator";
import styles from "./separator.module.css";
const meta = {
  title: "Primitives/Separator",
  component: Separator,
  tags: ["autodocs"],
} satisfies Meta<typeof Separator>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Horizontal: Story = {
  render: (args) => (
    <div>
      Crew release checklist
      <Separator {...args} />
      Crew setup for dispatchers
    </div>
  ),
};
export const Vertical: Story = {
  render: (args) => (
    <div className={styles.example}>
      Monthly
      <Separator {...args} orientation="vertical" />
      Yearly
    </div>
  ),
};
export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div>
      Incident review: dispatch outage
      <Separator {...args} />
      Crew setup for dispatchers at Rowanfield
    </div>
  ),
};
