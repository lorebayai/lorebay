import type { Meta, StoryObj } from "@storybook/react-vite";
import { Inbox, ListChecks } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { AppShellBleed } from "../../../blocks/shell/app-shell";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Tile } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import { AnswerOptions } from "../answer-options";
import {
  WaitingOnBanner,
  WaitingOnRecipients,
  type WaitingOnBannerStatus,
} from "./waiting-on-banner";
import styles from "./waiting-on-banner-stories.module.css";

const meta = {
  title: "Product/Requests/WaitingOnBanner",
  component: WaitingOnBanner,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof WaitingOnBanner>;

export default meta;
type Story = StoryObj;

function storyFixture<T>(value: T | undefined): T {
  if (!value)
    throw new Error(
      "The waiting banner needs its request and the people involved.",
    );
  return value;
}

const refund = storyFixture(world.requests.find(({ id }) => id === "r2"));
const twoDays = storyFixture(
  world.waitingOnOthers.find(({ id }) => id === "o1"),
);
const partner = storyFixture(
  world.waitingOnOthers.find(({ id }) => id === "o3"),
);
const refundObject = storyFixture(
  world.tasks.find(({ key }) => key === "T-41"),
);
const partnerObject = storyFixture(
  world.tasks.find(({ key }) => key === "T-48"),
);
const harbor = storyFixture(world.agents.find(({ id }) => id === "harbor"));

const refundTask = `${refundObject.key} ${refundObject.title}`;
const partnerTask = `${partnerObject.key} ${partnerObject.title}`;
const options = refund.options
  .slice(0, 2)
  .map((label) => ({ id: label, label }));
const you: WaitingOnBannerStatus = {
  state: "waiting",
  who: world.me.name,
  forViewer: true,
  age: refund.age,
  message: `answer below · or reply to ${refund.agent} in your chat`,
};
const partnerWaiting: WaitingOnBannerStatus = {
  state: "waiting",
  who: partner.who,
  age: partner.age,
  message: "Miles answers here or in their own chat",
};
const viewer: WaitingOnBannerStatus = {
  ...partnerWaiting,
  message: `${partnerWaiting.message} · you can read along`,
};
const older: WaitingOnBannerStatus = {
  state: "waiting",
  who: twoDays.who,
  age: twoDays.age,
  message: "Dana answers here or in their own chat",
};
const longest: WaitingOnBannerStatus = {
  ...you,
  age: "99+ d",
  message:
    "answer below · or reply to Reconciliation helper for EMEA in your chat",
};

const longestQuestion =
  "Before I refund order #4821 in full I need to know whether the $500 refund cap applies to orders paid by bank transfer, because the customer was charged twice, the second payment was reversed on Nov 19, and the store export still lists both payments as settled for the same order.";

type Notice = {
  title: string;
  question: string;
  status: WaitingOnBannerStatus;
};

const worstCase: Notice = {
  title:
    "T-41 Überweisung an Müller GmbH, Rechnungsprüfung für die Zahlungen im November",
  question: longestQuestion,
  status: longest,
};
const answerTime = "10:24 AM";

function NoticeCard({ title, question, status }: Notice) {
  return (
    <Tray>
      <TrayHeader icon={ListChecks} heading={<h3>{title}</h3>} />
      <Card className={styles.edge}>
        <WaitingOnBanner status={status} />
        <div className={styles.body}>
          <p className={styles.question}>{question}</p>
        </div>
      </Card>
    </Tray>
  );
}

function AnswerableRequest({
  answer,
  onAnswer,
  phone = false,
}: {
  answer?: string;
  onAnswer: (choice: string) => void;
  phone?: boolean;
}) {
  const result = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (answer) {
      result.current?.focus({ preventScroll: true });
    }
  }, [answer]);

  const status: WaitingOnBannerStatus = answer
    ? { state: "answered", time: answerTime, answer }
    : you;
  // Focusing the result announces the answer without a second live update.
  const banner = (
    <WaitingOnBanner
      ref={result}
      status={status}
      size={phone ? "phone" : "default"}
      settling={Boolean(answer)}
      tabIndex={answer ? -1 : undefined}
      aria-live={answer ? "off" : undefined}
      aria-label={
        answer ? `Answered: ${answer} · ${answerTime} · on the web` : undefined
      }
    />
  );
  const body = (
    <div className={styles.body}>
      {phone && (
        <h3 className={styles.object}>
          <Tile letter={harbor.name.charAt(0)} tone="tint-3" />
          <span>
            <span className={styles.key}>{refundObject.key}</span>{" "}
            {refundObject.title}
          </span>
        </h3>
      )}
      <p className={styles.question}>{refund.q}</p>
      {!answer && (
        <AnswerOptions
          className={styles.options}
          options={options}
          onPick={({ option }) => {
            onAnswer(option.label);
          }}
        />
      )}
    </div>
  );

  if (phone) {
    return (
      <>
        {banner}
        <Card className={styles.edge}>{body}</Card>
      </>
    );
  }

  return (
    <Tray>
      <TrayHeader icon={ListChecks} heading={<h3>{refundTask}</h3>} />
      <Card className={styles.edge}>
        {banner}
        {body}
      </Card>
    </Tray>
  );
}

function NoticeBarStory() {
  const [answer, setAnswer] = useState<string>();
  return (
    <main className={styles.stage}>
      <div className={styles.caption}>
        <h2>Notice bar</h2>
        <Button
          size="sm"
          variant="ghost"
          className={styles.reset}
          onClick={() => {
            setAnswer(undefined);
          }}
        >
          Reset demo
        </Button>
      </div>
      <div className={styles.grid}>
        <div className={styles.example}>
          <p>On another person</p>
          <NoticeCard
            title={partnerTask}
            question={partner.q}
            status={partnerWaiting}
          />
        </div>
        <div className={styles.example}>
          <p>On you</p>
          <AnswerableRequest answer={answer} onAnswer={setAnswer} />
        </div>
        <div className={styles.example}>
          <p>A Viewer sees it, and cannot answer</p>
          <NoticeCard
            title={partnerTask}
            question={partner.q}
            status={viewer}
          />
        </div>
        <div className={styles.example}>
          <p>Two days old</p>
          <NoticeCard title={refundTask} question={twoDays.q} status={older} />
        </div>
        <div className={styles.example}>
          <p>Worst case: a 300-character question, a long name</p>
          <NoticeCard {...worstCase} />
        </div>
      </div>
    </main>
  );
}

export const NoticeBar: Story = { render: () => <NoticeBarStory /> };

export const WorstCase: Story = {
  render: () => (
    <main className={styles.stage}>
      <div className={styles.snapshotStage}>
        <NoticeCard {...worstCase} />
      </div>
    </main>
  ),
};

export const Answered: Story = {
  render: () => (
    <main className={styles.stage}>
      <div className={styles.snapshotStage}>
        <NoticeCard
          title={refundTask}
          question={refund.q}
          status={{
            state: "answered",
            time: answerTime,
            answer: "Refund $320",
          }}
        />
      </div>
    </main>
  ),
};

export const RecipientRows: Story = {
  render: () => (
    <main className={styles.stage}>
      <div className={styles.recipientStage}>
        <Tray>
          <TrayHeader icon={Inbox} heading={<h3>{twoDays.q}</h3>} />
          <Card>
            <WaitingOnRecipients
              title="Needs two approvals"
              recipients={[
                {
                  id: "dana",
                  name: twoDays.who,
                  detail: `approves · asked ${twoDays.age} ago`,
                  state: "waiting",
                },
                {
                  id: "miles",
                  name: partner.who,
                  detail: `approves · asked ${twoDays.age} ago`,
                  state: "approved",
                },
              ]}
            />
          </Card>
        </Tray>
      </div>
    </main>
  ),
};

function PhoneStory() {
  const [answer, setAnswer] = useState<string>();
  return (
    <AppShellBleed className={styles.phone}>
      <AnswerableRequest answer={answer} onAnswer={setAnswer} phone />
    </AppShellBleed>
  );
}

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell space="research" section="Tasks">
      <PhoneStory />
    </PhoneStoryShell>
  ),
};
