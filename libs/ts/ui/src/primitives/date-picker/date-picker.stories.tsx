import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fireEvent, userEvent, within } from "storybook/test";
import { Button } from "../button";
import { Card } from "../card";
import { DatePicker, DateRangePicker } from "./";
import {
  DeadlineExample,
  PhoneDeadline,
  today,
  phoneGlobals,
  stagePhoneDeadline,
} from "./date-picker.examples";
import styles from "./date-picker.stories.module.css";

const meta = {
  title: "Primitives/DatePicker",
  component: DatePicker,
  subcomponents: { DateRangePicker },
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

export const Date: Story = { render: () => <DeadlineExample /> };
export const Word: Story = {
  render: () => <DeadlineExample defaultValue="2026-11-22" />,
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    const input = await body.findByRole("textbox");
    await userEvent.clear(input);
    await userEvent.paste("Sat, Dec 15");
    await userEvent.keyboard("{Enter}");
    await expect(
      body.getByRole("button", { name: "Due Dec 15" }),
    ).toBeVisible();
  },
};
export const Empty: Story = {
  render: () => <DeadlineExample defaultValue={null} />,
};
export const Invalid: Story = {
  render: () => <DeadlineExample />,
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    const input = await body.findByRole("textbox");
    await userEvent.clear(input);
    await userEvent.paste("feb 30");
    await userEvent.keyboard("{Enter}");
    await expect(body.getByRole("alert")).toHaveTextContent(
      "Not a date. Try Dec 12.",
    );
    input.blur();
  },
};
export const Chinese: Story = {
  globals: { locale: "zh-CN" },
  render: () => <DeadlineExample defaultValue="2026-11-28" />,
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    const input = await body.findByRole("textbox");
    await expect(input).toHaveValue("11月28日周六");
    await userEvent.clear(input);
    await userEvent.paste("11月29日周六");
    const popup = await body.findByRole("dialog", { name: "Deadline" });
    await expect(popup).toHaveAttribute("data-previewing");
    await fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    await expect(
      body.getByRole("button", { name: "Due 11月28日" }),
    ).toHaveAttribute("aria-expanded", "true");
    await userEvent.clear(input);
    await userEvent.paste("2026年12月5日");
    await expect(popup).toHaveAttribute("data-previewing");
    await userEvent.clear(input);
    await userEvent.paste("明天");
    await userEvent.keyboard("{Enter}");
    await expect(
      body.getByRole("button", { name: "Due tomorrow" }),
    ).toBeVisible();
  },
};
export const WorstCase: Story = {
  render: () => (
    <DeadlineExample
      defaultValue="2098-12-31"
      title="Crew launch for Müller GmbH and everyone on the external implementation team"
    />
  ),
};
export const Disabled: Story = {
  render: () => (
    <>
      <DeadlineExample defaultOpen={false} disabled />
      <div className={styles.exportStage}>
        <div className={styles.exportBar}>
          <DateRangePicker today={today} disabled />
        </div>
      </div>
    </>
  ),
};

export const OpenOnPhone: Story = {
  globals: phoneGlobals,
  render: () => (
    <main className={styles.phoneStage}>
      <h1>Crew launch</h1>
      <Card size="tight">
        <PhoneDeadline />
      </Card>
    </main>
  ),
  play: stagePhoneDeadline,
};

export const RangeForExports: Story = {
  render: () => (
    <main className={styles.exportStage}>
      <div className={styles.exportBar}>
        <span id="spend-export-label">Spend export</span>
        <DateRangePicker
          today={today}
          labelId="spend-export-label"
          defaultOpen
        />
        <Button>Export CSV</Button>
      </div>
    </main>
  ),
};

export const RequiredDate: Story = {
  render: () => <DeadlineExample allowClear={false} />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const field = await page.findByRole("textbox");
    await userEvent.clear(field);
    await userEvent.keyboard("{Enter}");
    await expect(field).toHaveValue("Sat, Dec 12");
    await expect(
      page.queryByRole("button", { name: "No deadline" }),
    ).not.toBeInTheDocument();
  },
};

export const RequiredDateOnPhone: Story = {
  globals: phoneGlobals,
  render: () => (
    <DeadlineExample
      presentation="sheet"
      defaultOpen={false}
      allowClear={false}
    />
  ),
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: /Dec 12/u }));
    const sheet = within(await page.findByRole("dialog", { name: "Deadline" }));
    await expect(sheet.getByRole("button", { name: "Done" })).toBeEnabled();
    await expect(
      sheet.queryByRole("button", { name: "Clear the deadline" }),
    ).not.toBeInTheDocument();
  },
};
