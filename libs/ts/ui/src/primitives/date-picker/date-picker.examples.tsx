import { formatDate } from "@ui-sdk/core/date";
import { expect, userEvent, within } from "storybook/test";
import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../icon";
import { Card } from "../card";
import { StateChip } from "../state-chip";
import { DatePicker, type DatePickerProps } from "./";
import styles from "./date-picker.stories.module.css";

export const today = "2026-11-21";
export const initialDeadline = "2026-12-12";
export const phoneGlobals = { viewport: { value: "phone", isRotated: false } };

export function DeadlineExample({
  status = <StateChip tone="off">Off track</StateChip>,
  title = "Crew launch",
  byline = "Customer research · Elena Ortiz",
  ...props
}: DatePickerProps & { status?: ReactNode; title?: string; byline?: string }) {
  return (
    <main className={styles.deadlineStage}>
      <Card size="tight" className={styles.goalCard}>
        <div className={styles.goalHeader}>
          <b>{title}</b>
          {status}
        </div>
        <p className={styles.byline}>{byline}</p>
        <DatePicker
          defaultValue={initialDeadline}
          today={today}
          presentation="popover"
          defaultOpen
          {...props}
        />
      </Card>
    </main>
  );
}

function dueValue(date: string | null) {
  return date
    ? formatDate(date, "en-US", { month: "short", day: "numeric" })
    : "None";
}

export function PhoneDeadline({
  initial = initialDeadline,
}: { initial?: string } = {}) {
  return (
    <DatePicker
      today={today}
      defaultValue={initial}
      presentation="sheet"
      renderTrigger={<button className={styles.dueRow} />}
      triggerLabel={(date) => `Due ${dueValue(date)}`}
      triggerChildren={(date) => (
        <>
          <span>{"Due "}</span>
          <b>{dueValue(date)}</b>
          <Icon icon={ChevronRight} />
        </>
      )}
    />
  );
}

export async function stagePhoneDeadline({
  canvasElement,
  initial = initialDeadline,
}: {
  canvasElement: HTMLElement;
  initial?: string;
}) {
  const body = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    body.getByRole("button", { name: `Due ${dueValue(initial)}` }),
  );
  const dialog = await body.findByRole("dialog", { name: "Deadline" });
  await userEvent.click(
    within(dialog).getByRole("button", { name: "Tomorrow" }),
  );
  await expect(
    within(dialog).getByText("Tomorrow", { selector: "strong" }),
  ).toBeVisible();
  dialog.focus({ preventScroll: true });
}
