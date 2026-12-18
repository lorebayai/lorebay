import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { LinePicker, type LinePickerProps } from "./line-picker";
import styles from "./line-picker-stories.module.css";

function Example({ value: initial, ...props }: LinePickerProps) {
  const [value, setValue] = useState(initial);
  return <LinePicker {...props} value={value} onValueChange={setValue} />;
}

const meta = {
  title: "Patterns/LinePicker",
  component: LinePicker,
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <div className={styles.stage}>
        <Story />
      </div>
    ),
  ],
  render: (args) => <Example {...args} />,
  args: {
    label: "Lines to share",
    lines: [
      "Keep replies to three bullets, then the numbers.",
      "Quote prices in euros, without cents.",
      "",
      "Meeting notes: decisions first, then who does what.",
    ],
    value: null,
    onValueChange: () => undefined,
  },
} satisfies Meta<typeof LinePicker>;
export default meta;
type Story = StoryObj<typeof meta>;

export const NothingChosen: Story = {};
export const OneLine: Story = { args: { value: { first: 2, last: 2 } } };
export const SeveralLines: Story = { args: { value: { first: 1, last: 4 } } };

export const OnPhone: Story = {
  args: {
    lines: [
      "Antworten immer zweisprachig, Rückerstattungsbedingungen zuerst.",
      "https://rowanfield.example/handbook/partner-refunds/outside-the-eu/before-the-holiday-cutoff",
      "",
      "Keep replies to three bullets, then the numbers.",
    ],
    value: { first: 1, last: 2 },
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
