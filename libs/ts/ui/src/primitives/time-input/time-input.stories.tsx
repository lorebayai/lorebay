import type { Meta, StoryObj } from "@storybook/react-vite";
import { CircleAlert } from "lucide-react";
import { useId, useState } from "react";
import { expect, fireEvent, within } from "storybook/test";
import { Icon } from "../../icon";
import { Field, FieldLabel } from "../field";
import { VisuallyHidden } from "../visually-hidden";
import { TimeInput, type TimeInputProps } from "./time-input";
import styles from "./time-input.stories.module.css";

const meta = {
  title: "Primitives/TimeInput",
  component: TimeInput,
  tags: ["autodocs"],
  args: { defaultValue: 480, placeholder: "Add time" },
} satisfies Meta<typeof TimeInput>;

export default meta;
type Story = StoryObj<typeof meta>;

function TimeField({
  label = "Summary email at",
  ...props
}: TimeInputProps & { label?: string }) {
  const errorId = useId();
  const [invalid, setInvalid] = useState(false);

  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <TimeInput
        {...props}
        aria-describedby={invalid ? errorId : undefined}
        onInvalidChange={setInvalid}
      />
      {invalid && (
        <p id={errorId} className={styles.error} role="alert">
          <Icon icon={CircleAlert} className={styles.alert} />
          <span>
            Use a time like {props.clock === "24" ? "08:00" : "8:00 AM"}.
          </span>
        </p>
      )}
    </Field>
  );
}

export const Typed: Story = { render: (args) => <TimeField {...args} /> };
export const TwentyFourHour: Story = { ...Typed, args: { clock: "24" } };
export const Settings: Story = {
  ...TwentyFourHour,
  args: { ...TwentyFourHour.args, appearance: "settings" },
  render: (args) => (
    <main aria-labelledby="notification-settings">
      <VisuallyHidden render={<h1 id="notification-settings" />}>
        Notification settings
      </VisuallyHidden>
      <TimeField {...args} />
    </main>
  ),
};
export const SettingsOnPhone: Story = {
  ...Settings,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Empty: Story = { ...Typed, args: { defaultValue: null } };
export const Disabled: Story = { ...Typed, args: { disabled: true } };

export const Invalid: Story = {
  ...Typed,
  play: async ({ canvasElement }) => {
    const field = within(canvasElement).getByRole("textbox");
    await fireEvent.input(field, { target: { value: "25:00" } });
    await fireEvent.keyDown(field, { key: "Enter" });
  },
};

export const OnPhone: Story = {
  ...Typed,
  globals: { viewport: { value: "phone", isRotated: false } },
  args: { defaultValue: 1320, placeholder: "Start" },
  render: (args) => <TimeField {...args} label="From" />,
};

export const LongLabel: Story = {
  ...OnPhone,
  render: (args) => (
    <TimeField
      {...args}
      label="Summary email for Rowanfield onboarding and partner requests"
    />
  ),
};

export const Chinese: Story = {
  ...Typed,
  globals: { locale: "zh-CN" },
  args: { defaultValue: null },
  play: async ({ canvasElement }) => {
    const field = within(canvasElement).getByRole("textbox");
    await fireEvent.input(field, { target: { value: "０９：３０" } });
    await fireEvent.keyDown(field, { key: "Enter" });
    await expect(field).toHaveValue("09:30");
    await fireEvent.input(field, { target: { value: "下午3:15" } });
    await fireEvent.keyDown(field, { key: "Enter" });
    await expect(field).toHaveValue("15:15");
  },
};
