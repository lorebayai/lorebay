import type { Meta, StoryObj } from "@storybook/react-vite";
import { Toggle } from "@ui-sdk/react/toggle";
import { CircleAlert } from "lucide-react";
import { useId, useState } from "react";
import { fireEvent, within } from "storybook/test";
import { Icon } from "../../icon";
import { Card } from "../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import { Switch, SwitchThumb } from "../../primitives/switch";
import { TimeInput, type TimeInputProps } from "../../primitives/time-input";
import styles from "../../primitives/time-input/time-input.stories.module.css";
import { PhoneStoryShell } from "../story-data/phone-story-shell";

const meta = {
  title: "Product/Compositions/TimeInput",
  parameters: { layout: "fullscreen" },
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const weekdays = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
];

function ReminderSettings({
  initiallyEmpty = false,
  initiallyOff = false,
}: {
  initiallyEmpty?: boolean;
  initiallyOff?: boolean;
}) {
  const id = useId();
  const [clock, setClock] =
    useState<NonNullable<TimeInputProps["clock"]>>("12");
  const [digest, setDigest] = useState<number | null>(
    initiallyEmpty ? null : 480,
  );
  const [from, setFrom] = useState<number | null>(1320);
  const [to, setTo] = useState<number | null>(420);
  const [quiet, setQuiet] = useState(!initiallyOff);
  const [digestInvalid, setDigestInvalid] = useState(false);
  const [fromInvalid, setFromInvalid] = useState(false);
  const [toInvalid, setToInvalid] = useState(false);
  const noDigest = !digestInvalid && digest === null;
  const rangeInvalid = fromInvalid || toInvalid;
  const nextDay = !rangeInvalid && from !== null && to !== null && to <= from;
  const example = `Use a time like ${clock === "24" ? "08:00" : "8:00 AM"}.`;

  return (
    <div className={styles.settings}>
      <div className={styles.top}>
        <span id={`${id}-zone`} className={styles.zone}>
          Times in Los Angeles
        </span>
        <SegmentedControl
          className={styles.clock}
          aria-label="Clock"
          value={clock}
          onValueChange={(next) => {
            if (next === "12" || next === "24") setClock(next);
          }}
        >
          <SegmentedControlItem value="12">12 h</SegmentedControlItem>
          <SegmentedControlItem value="24">24 h</SegmentedControlItem>
        </SegmentedControl>
      </div>

      <Card size="tight" className={styles.card}>
        <div className={styles.digest}>
          <label htmlFor={`${id}-digest`} className={styles.label}>
            Summary email at
          </label>
          <TimeInput
            id={`${id}-digest`}
            clock={clock}
            value={digest}
            placeholder="Add time"
            aria-describedby={[
              digestInvalid && `${id}-digest-error`,
              `${id}-zone`,
              noDigest && `${id}-empty`,
            ]
              .filter(Boolean)
              .join(" ")}
            onValueChange={setDigest}
            onInvalidChange={setDigestInvalid}
          />
        </div>
        {digestInvalid && (
          <TimeError id={`${id}-digest-error`}>{example}</TimeError>
        )}
        {noDigest && (
          <p id={`${id}-empty`} className={styles.note}>
            No summary email until you add a time.
          </p>
        )}
      </Card>

      <Card size="tight" className={styles.card}>
        <div className={styles.quiet}>
          <div className={styles.words}>
            <span id={`${id}-quiet`} className={styles.label}>
              Quiet hours
            </span>
            <span id={`${id}-quiet-note`} className={styles.note}>
              Notifications wait until quiet hours end.
            </span>
          </div>
          <Switch
            aria-labelledby={`${id}-quiet`}
            aria-describedby={`${id}-quiet-note`}
            checked={quiet}
            onCheckedChange={setQuiet}
          >
            <SwitchThumb />
          </Switch>
        </div>

        <div
          className={styles.range}
          role="group"
          aria-labelledby={`${id}-quiet`}
        >
          <label htmlFor={`${id}-from`}>From</label>
          <TimeInput
            id={`${id}-from`}
            clock={clock}
            value={from}
            placeholder="Start"
            disabled={!quiet}
            aria-describedby={fromInvalid ? `${id}-range-error` : undefined}
            onValueChange={setFrom}
            onInvalidChange={setFromInvalid}
          />
          <label htmlFor={`${id}-to`}>To</label>
          <TimeInput
            id={`${id}-to`}
            clock={clock}
            value={to}
            placeholder="End"
            disabled={!quiet}
            aria-describedby={
              toInvalid
                ? `${id}-range-error`
                : nextDay
                  ? `${id}-next`
                  : undefined
            }
            onValueChange={setTo}
            onInvalidChange={setToInvalid}
          />
          {nextDay && (
            <span id={`${id}-next`} className={styles.next}>
              next day
            </span>
          )}
        </div>
        {rangeInvalid && (
          <TimeError id={`${id}-range-error`}>{example}</TimeError>
        )}
        <div className={styles.days} role="group" aria-label="Quiet days">
          {weekdays.map((day) => (
            <Toggle
              key={day}
              className={styles.day}
              aria-label={day}
              disabled={!quiet}
              defaultPressed={day !== "Saturday" && day !== "Sunday"}
            >
              {day[0]}
            </Toggle>
          ))}
        </div>
      </Card>
    </div>
  );
}

function TimeError({ id, children }: { id: string; children: string }) {
  return (
    <p id={id} className={styles.error} role="alert">
      <Icon icon={CircleAlert} className={styles.alert} />
      <span>{children}</span>
    </p>
  );
}

export const Set: Story = {
  render: () => (
    <main className={styles.stage}>
      <ReminderSettings />
    </main>
  ),
};
export const Empty: Story = {
  render: () => (
    <main className={styles.stage}>
      <ReminderSettings initiallyEmpty />
    </main>
  ),
};
export const Invalid: Story = {
  ...Set,
  play: async ({ canvasElement }) => {
    const digest = within(canvasElement).getByRole("textbox", {
      name: "Summary email at",
    });
    await fireEvent.input(digest, { target: { value: "25:00" } });
    await fireEvent.keyDown(digest, { key: "Enter" });
  },
};
export const Off: Story = {
  render: () => (
    <main className={styles.stage}>
      <ReminderSettings initiallyOff />
    </main>
  ),
};
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Me" push={{ back: "Me", title: "Notifications" }}>
        <ReminderSettings />
      </PhoneStoryShell>
    </div>
  ),
};
