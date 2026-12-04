import type { Meta, StoryObj } from "@storybook/react-vite";
import { Coins, Inbox } from "lucide-react";
import type { KeyboardEvent } from "react";
import { Card } from "../../primitives/card";
import {
  AnswerExample,
  ReasonExample,
  ReasonSamples,
} from "../../primitives/textarea/textarea.examples";
import styles from "../../primitives/textarea/textarea-stories.module.css";
import { Tray, TrayHeader } from "../../primitives/tray";
import { RequestRow } from "../requests/request-row";
import { storyRequest } from "../requests/request-row/request-row.fixtures";
import { StatusLabel } from "../shared/status-label";
import { PhoneStoryShell } from "../story-data/phone-story-shell";

const meta = {
  title: "Product/Compositions/Textarea",
  parameters: { controls: { disable: true } },
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const approval = storyRequest("r1");
const question = storyRequest("r2");
const writing =
  "The invoice bills 3,400 boxes; the October order was for 3,000.";
const near =
  "The invoice bills 3,400 partner-kit boxes, but the October order was for 3,000. Ask Tidewater for a corrected invoice before you try again, and send it to Dana once the numbers match.";
const over =
  "The invoice bills 3,400 partner-kit boxes, but the October order was for 3,000. Ask Tidewater Print for a corrected invoice before you try again, and send it to Dana for approval once the numbers match the order.";
const longReason =
  "See https://rowanfield.example/ops/vendors/tidewater-print-and-packaging/invoices/2026-10/INV-004821-corrected.pdf first.";
const sampleAnswer = "Refund $320 now, and the rest once the box is back.";
const longAnswer =
  "Refund $320 now and the rest after https://rowanfield.example/research/returns/RMA-004821-crushed-box-partner-kit is scanned back in.";

function ReasonTray({
  value,
  sent,
  phone = false,
  worst = false,
}: {
  value?: string;
  sent?: boolean;
  phone?: boolean;
  worst?: boolean;
}) {
  const request = worst
    ? {
        ...approval.data,
        question:
          "Pay Tidewater Print & Packaging Co. for October's 3,400 partner-kit boxes, rush fee and freight included?",
        figure: "$1,284,000.00",
      }
    : approval.data;
  const tray = (
    <Tray>
      <TrayHeader icon={Coins} heading={<h2>Scout's approval</h2>} />
      <Card>
        <RequestRow className={styles.summary} request={request} />
        <ReasonExample
          phone={phone}
          initialValue={value}
          initialSent={sent}
          placeholder="Tell Scout what to change"
          description="Scout reads this before it tries again."
          confirmation={
            <>
              <StatusLabel object="request" state="declined" />
              <p>Scout has your reason.</p>
            </>
          }
        />
      </Card>
    </Tray>
  );
  return phone ? (
    <PhoneStoryShell tab="Inbox" push={{ back: "Inbox", title: "Decline" }}>
      {tray}
    </PhoneStoryShell>
  ) : (
    <div className={styles.stage}>
      {tray}
      <ReasonSamples
        disabledPlaceholder="Tell Scout what to change"
        disabledDescription="Scout withdrew this request."
        readOnlyDescription="Sent to Scout"
      />
    </div>
  );
}

function submitAnswerOnEnter(event: KeyboardEvent) {
  const editor = event.target;
  // eslint-disable-next-line @typescript-eslint/no-deprecated -- Safari can finish composition before its Enter event.
  const imeKey = event.nativeEvent.keyCode === 229;
  if (
    !(editor instanceof HTMLTextAreaElement) ||
    !editor.form ||
    !event.currentTarget.contains(editor.form) ||
    event.defaultPrevented ||
    event.key !== "Enter" ||
    event.shiftKey ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.nativeEvent.isComposing ||
    imeKey
  )
    return;

  // The specimen handles uncanceled Enter at the target.
  event.preventDefault();
  editor.form.requestSubmit();
}

function AnswerTray({
  initialAnswer,
  initialValue,
  worst = false,
}: {
  initialAnswer?: string;
  initialValue?: string;
  worst?: boolean;
}) {
  const request = worst
    ? {
        ...question.data,
        question:
          "Refund order #4821 in full? The customer says the box arrived crushed and the Crew launch preview inside won't open.",
        figure: "$12,840.00",
      }
    : question.data;
  return (
    <div className={styles.stage} onKeyDownCapture={submitAnswerOnEnter}>
      <Tray>
        <TrayHeader icon={Inbox} heading={<h2>Waiting on you</h2>} />
        <Card className={styles.answerCard}>
          <AnswerExample
            context={
              worst
                ? "It's $12,840.00, over the $500 refund cap."
                : question.why
            }
            label="Your answer to Harbor"
            placeholder="Write your answer to Harbor"
            initialAnswer={initialAnswer}
            initialValue={initialValue}
          >
            {({ editor, result, held, collapsed }) => (
              <RequestRow
                className={styles.rowWithEditor}
                request={request}
                actions={held ? undefined : editor}
                result={held ? result : undefined}
                collapsed={collapsed}
              />
            )}
          </AnswerExample>
        </Card>
      </Tray>
    </div>
  );
}

export const Reason: Story = { render: () => <ReasonTray /> };
export const Writing: Story = { render: () => <ReasonTray value={writing} /> };
export const NearLimit: Story = { render: () => <ReasonTray value={near} /> };
export const OverLimit: Story = { render: () => <ReasonTray value={over} /> };
export const ReasonSent: Story = {
  render: () => <ReasonTray value={writing} sent />,
};
export const OnPhone: Story = {
  render: () => <ReasonTray phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Answer: Story = { render: () => <AnswerTray /> };
export const AnswerSent: Story = {
  render: () => <AnswerTray initialAnswer={sampleAnswer} />,
};
export const WorstCaseReason: Story = {
  render: () => <ReasonTray worst value={longReason} />,
};
export const WorstCaseOnPhone: Story = {
  render: () => <ReasonTray phone worst value={longReason} />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const WorstCaseAnswer: Story = {
  render: () => <AnswerTray worst initialValue={longAnswer} />,
};
export const WorstCaseAnswerSent: Story = {
  render: () => <AnswerTray worst initialAnswer={longAnswer} />,
};
