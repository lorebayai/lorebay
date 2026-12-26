import { refundReviewPane } from "../story-data/request-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";
import { useState } from "react";
import { Button } from "../../primitives/button";
import { KindMark, kindIcons, type ActivityKind } from "../requests/kind-mark";
import { QueueRow } from "../requests/queue-row";
import { RequestChip } from "../requests/request-chip";
import {
  OutcomeLine,
  PhonePane,
  RequestPane,
  RequestRef,
} from "../requests/request-pane";
import { storyRequest } from "../requests/request-row/request-row.fixtures";
import { VerbCounts } from "../requests/verb-counts";
import { reconciliationRequest } from "../story-data/work-examples";
import { agent, space, world } from "../story-data/world";
import styles from "./request-parts-stories.module.css";

const meta = {
  title: "Product/Requests/Inbox parts",
  parameters: { layout: "fullscreen", controls: { disable: true } },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const question = storyRequest("r2");
const requests = [question, ...["r1", "r3", "r4"].map(storyRequest)];
const harbor = agent("Harbor") ?? world.worstCase.agent;
const room = { href: "/spaces/ops", label: question.data.space };
const questionTarget = question.data.target;
if (!questionTarget) throw new Error("The sample question requires a target");
const target = {
  href: questionTarget.href,
  title: questionTarget.title,
  objectKey: questionTarget.objectKey,
};
const longName = world.worstCase.longNonLatinName;

const narrow = {
  parameters: {
    viewport: {
      options: {
        phone320: {
          name: "Phone 320",
          styles: { width: "320px", height: "735px" },
          type: "mobile",
        },
      },
    },
  },
  globals: { viewport: { value: "phone320", isRotated: false } },
} satisfies Partial<Story>;

function MarksExample({ worst = false }: { worst?: boolean }) {
  return (
    <ul className={worst ? styles.largeMarks : styles.marks}>
      {(Object.keys(kindIcons) as ActivityKind[]).map((kind, index) => {
        const actor =
          index % 3 === 0
            ? { type: "org" as const, name: world.org.name }
            : index % 3 === 1
              ? { type: "agent" as const, name: harbor.name, tint: harbor.tint }
              : { name: longName };
        return (
          <li key={kind}>
            <KindMark actor={actor} kind={kind} />
            {kind} · {actor.name}
          </li>
        );
      })}
    </ul>
  );
}

export const Marks: Story = { render: () => <MarksExample /> };
export const MarksAt320LargeText: Story = {
  ...narrow,
  render: () => <MarksExample worst />,
};

function Rows({
  phone = false,
  worst = false,
}: {
  phone?: boolean;
  worst?: boolean;
}) {
  const [selected, select] = useState("r1");
  const [held, setHeld] = useState(true);
  const items = worst
    ? [
        {
          id: reconciliationRequest.id,
          data: {
            ...reconciliationRequest,
            space: space(reconciliationRequest.spaceId)?.name,
            target: undefined,
          },
        },
        ...requests,
      ]
    : requests;
  return (
    <div className={worst ? styles.largeText : styles.stage}>
      {items.map(({ id, data }, index) => (
        <QueueRow
          key={id}
          id={id}
          kind={data.kind}
          actor={{
            type: "agent",
            name: data.asker?.name ?? world.me.name,
            tint: agent(data.asker?.name ?? "")?.tint,
          }}
          words={data.question}
          when={data.age}
          detail={
            held && id === question.id
              ? "Answered Refund $640"
              : `${data.asker?.name ?? world.me.name} · ${data.target?.title ?? data.space ?? ""}`
          }
          detailSuffix={index === 3 ? "you can also decide" : undefined}
          phone={phone}
          pressed={selected === id}
          choose={() => {
            select(id);
          }}
          outcomeCue={index === 2}
          onUndo={
            held && id === question.id
              ? () => {
                  setHeld(false);
                }
              : undefined
          }
        />
      ))}
    </div>
  );
}

export const Queue: Story = {
  render: () => <Rows />,
  play: async ({ canvas }) => {
    const undo = await canvas.findByRole("button", { name: /^Undo / });
    await expect(undo.getAttribute("aria-label")).toContain(
      question.data.question,
    );
    await expect(undo.getAttribute("aria-label")).not.toContain(question.id);
  },
};
export const QueueAt320: Story = { ...narrow, render: () => <Rows phone /> };
export const QueueLargeText: Story = {
  ...narrow,
  render: () => <Rows phone worst />,
};

const counts = [
  { verb: "answer", count: 108 },
  { verb: "approve", count: 3 },
  { verb: "review", count: 2 },
  { verb: "decide", count: 1 },
] as const;

export const Counts: Story = {
  render: () => (
    <div className={styles.stage}>
      <VerbCounts counts={counts} />
      <VerbCounts counts={counts.slice(1, 3)} />
      <VerbCounts counts={counts} loading />
    </div>
  ),
};

export const CountsAt320LargeText: Story = {
  ...narrow,
  render: () => (
    <div className={styles.largeText}>
      <VerbCounts counts={counts} phone />
    </div>
  ),
};

function PaneExample({
  phone = false,
  worst = false,
  outcome = false,
  flow = false,
}: {
  phone?: boolean;
  worst?: boolean;
  outcome?: boolean;
  flow?: boolean;
}) {
  const [open, setOpen] = useState(true);
  const { data, options } = worst ? refundReviewPane : question;
  const [answer, setAnswer] = useState(outcome ? options[0] : undefined);
  const pane = (
    <RequestPane
      flow={flow}
      head={
        <>
          <RequestChip kind={data.kind} blocking={!answer} />
          {!worst && <RequestRef space={room} target={target} />}
        </>
      }
      words={<h2 className={styles.words}>{data.question}</h2>}
      evidence={
        <p className={styles.words}>
          {data.asker?.name}
          {"meanwhile" in data && data.meanwhile ? ` · ${data.meanwhile}` : ""}
        </p>
      }
      footer={
        <div className={styles.actions}>
          {options.map((option, index) => (
            <Button
              key={option}
              variant={index === 0 ? "primary" : "secondary"}
              onClick={() => {
                setAnswer(option);
              }}
            >
              {option}
            </Button>
          ))}
        </div>
      }
      outcome={
        answer ? (
          <OutcomeLine
            words={`Answered ${answer}`}
            detail={`Relayed by ${data.asker?.name ?? world.me.name}`}
            action={{
              label: "Undo",
              run: () => {
                setAnswer(undefined);
              },
            }}
          />
        ) : undefined
      }
    />
  );
  return (
    <div className={worst ? styles.largeText : styles.stage}>
      {phone ? (
        <>
          <Button
            onClick={() => {
              setOpen(true);
            }}
          >
            Open request
          </Button>
          {open && (
            <PhonePane
              title={data.question}
              close={() => {
                setOpen(false);
              }}
            >
              {pane}
            </PhonePane>
          )}
        </>
      ) : (
        pane
      )}
    </div>
  );
}

export const Pane: Story = { render: () => <PaneExample /> };
export const Outcome: Story = { render: () => <PaneExample outcome /> };
export const PhoneAt320: Story = {
  ...narrow,
  render: () => <PaneExample phone outcome />,
};
export const PhoneLargeText: Story = {
  ...narrow,
  render: () => <PaneExample phone worst flow />,
};
