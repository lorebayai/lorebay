import type { Meta, StoryObj } from "@storybook/react-vite";
import { useRef, useState } from "react";
import { expect, userEvent, within } from "storybook/test";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { agent, world } from "../../story-data/world";
import { PhonePane, RequestPane } from "../request-pane";
import { ProvenanceLine } from "../../shared/provenance-line";
import {
  storyRequest,
  worstQuestion,
} from "../request-row/request-row.fixtures";
import { useQuestionPreview } from "../request-row/use-question-preview";
import {
  AnswerOptions,
  type AnswerOptionsInitialState,
  type AnswerOptionsProps,
} from "./answer-options";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import styles from "./answer-options-stories.module.css";

const frames = [
  "Idle",
  "Keys shown",
  "Held",
  "Recorded",
  "Own answer",
  "Written answer recorded",
  "Until opened",
  "Lost race",
] as const;

type Frame = (typeof frames)[number];
type Placement = NonNullable<AnswerOptionsProps["variant"]> | "phone";

const regularQuestion = storyRequest("r2");

function Example({
  placement = "inline",
  frame = "Idle",
  worst = false,
  recommended = placement !== "inline",
  layout,
  writeOnly = false,
}: {
  placement?: Placement;
  frame?: Frame;
  worst?: boolean;
  recommended?: boolean;
  layout?: AnswerOptionsProps["layout"];
  writeOnly?: boolean;
}) {
  const scopeRef = useRef<HTMLDivElement>(null);
  const {
    data,
    options: labels,
    why,
    fallback,
  } = worst ? worstQuestion : regularQuestion;
  const quote =
    frame === "Until opened" && !worst
      ? `“${why ?? ""} ${data.question} ${fallback ?? ""}”`
      : `“${data.question}”`;
  const { measure, preview, expand, firstAction } = useQuestionPreview(
    quote,
    frame === "Until opened",
    "more",
  );
  const options = labels.map((label, index) => ({
    id: label,
    label,
    recommended: recommended && index === 1,
    ...(label === "Write another answer" ? { own: true as const } : {}),
  }));
  const [first, second] = options;
  const own = options.at(-1);
  if (!first || !second || !own) {
    throw new Error(
      "The lost-race example needs distinct options for the picked and recorded answers.",
    );
  }
  const initialPick = { option: first, keyboard: true };
  const initial: Partial<Record<Frame, AnswerOptionsInitialState>> = {
    Held: { kind: "held", pick: initialPick },
    Recorded: { kind: "recorded", pick: initialPick, time: "10:24 AM" },
    "Own answer": { kind: "editor", option: own },
    "Written answer recorded": {
      kind: "recorded",
      pick: {
        option: own,
        keyboard: true,
        text: "Keep the wording and link to the FAQ.",
      },
      time: "10:24 AM",
    },
  };
  const alreadyAnswered =
    frame === "Lost race"
      ? { answer: first.label, picked: second.label, time: "10:24 AM" }
      : undefined;
  const phone = placement === "phone";
  const card = (
    <Card
      size={phone ? "tight" : "default"}
      className={styles.card}
      ref={scopeRef}
    >
      {data.asker && (
        <ProvenanceLine
          segments={[
            {
              kind: "agent",
              name: data.asker.name,
              forName: data.asker.forName,
              harness: data.asker.harness
                ? { harness: data.asker.harness }
                : undefined,
            },
          ]}
        />
      )}
      <p className={styles.question}>
        {preview ?? quote}
        {preview != null && (
          <>
            …{" "}
            <Button
              className={styles.more}
              variant="ghost"
              aria-label="more of the question"
              onClick={expand}
            >
              more
            </Button>
          </>
        )}
        {frame === "Until opened" && (
          <span className={styles.measure} ref={measure} aria-hidden="true" />
        )}
      </p>
      {preview != null && (
        <p className={styles.hint}>Read the whole question to answer.</p>
      )}
      <div className={styles.actions} ref={firstAction}>
        <AnswerOptions
          asker={
            data.asker && {
              name: worst ? world.worstCase.longNonLatinName : data.asker.name,
              tint: agent("Harbor")?.tint,
            }
          }
          options={writeOnly ? [own] : options}
          variant={phone ? "stacked" : placement}
          layout={layout}
          scopeRef={scopeRef}
          initialState={initial[frame]}
          alreadyAnswered={alreadyAnswered}
          disabled={preview != null}
          showKeys={frame === "Keys shown"}
        />
      </div>
    </Card>
  );
  return phone ? (
    <section className={styles.phone} aria-label="Inbox">
      <p className={styles.group}>Blocking · 1</p>
      {card}
    </section>
  ) : (
    <div className={styles.stage}>{card}</div>
  );
}

const placements = [
  ["inline", "Inline buttons"],
  ["stacked", "Stacked full width"],
  ["phone", "Phone"],
] as const;

function Examples({
  initialFrame = "Idle",
  initialWorst = false,
}: {
  initialFrame?: Frame;
  initialWorst?: boolean;
}) {
  const [frame, setFrame] = useState<Frame>(initialFrame);
  const [worst, setWorst] = useState(initialWorst);
  return (
    <div className={styles.examples}>
      <div className={styles.selectors}>
        <SegmentedControl
          className={styles.selector}
          value={frame}
          onValueChange={(value) => {
            setFrame(value as Frame);
          }}
          aria-label="State"
        >
          {frames.map((name) => (
            <SegmentedControlItem key={name} value={name}>
              {name}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <SegmentedControl
          className={styles.selector}
          value={worst ? "worst" : "demo"}
          onValueChange={(value) => {
            setWorst(value === "worst");
          }}
          aria-label="Data"
        >
          <SegmentedControlItem value="demo">Demo</SegmentedControlItem>
          <SegmentedControlItem value="worst">Worst case</SegmentedControlItem>
        </SegmentedControl>
      </div>
      <div className={styles.forms}>
        {placements.map(([placement, name]) => (
          <figure key={placement} className={styles.form}>
            <figcaption>{name}</figcaption>
            <Example
              key={`${frame}-${worst ? "worst" : "demo"}`}
              placement={placement}
              frame={frame}
              worst={worst}
            />
          </figure>
        ))}
      </div>
    </div>
  );
}

const meta = {
  title: "Product/Requests/AnswerOptions",
  component: Example,
  parameters: { layout: "padded", controls: { disable: true } },
} satisfies Meta<typeof Example>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Inline: Story = {};
export const InlineRecommended: Story = { args: { recommended: true } };
export const Stacked: Story = { args: { placement: "stacked" } };
export const Phone: Story = {
  args: { placement: "phone" },
  render: (args) => (
    <PhoneStoryShell tab="Inbox" inbox={5}>
      <Example {...args} />
    </PhoneStoryShell>
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const QuestionWithoutChoices: Story = {
  name: "Question without choices",
  args: { placement: "stacked", writeOnly: true },
};
export const QuestionWithoutChoicesPhone: Story = {
  ...Phone,
  name: "Question without choices on a phone",
  args: { placement: "phone", writeOnly: true },
};
export const RecordLayout: Story = {
  args: { placement: "phone", layout: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const CompactRecordLayout: Story = {
  args: { placement: "phone", layout: "compact" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const KeysShown: Story = {
  render: () => <Examples initialFrame="Keys shown" />,
};
export const Held: Story = { render: () => <Examples initialFrame="Held" /> };
export const Recorded: Story = {
  render: () => <Examples initialFrame="Recorded" />,
};
export const OwnAnswer: Story = {
  render: () => <Examples initialFrame="Own answer" />,
};
export const WrittenAnswerRecorded: Story = {
  render: () => <Examples initialFrame="Written answer recorded" />,
};
export const UntilOpened: Story = {
  render: () => <Examples initialFrame="Until opened" />,
};
export const LostRace: Story = {
  render: () => <Examples initialFrame="Lost race" />,
};
export const WorstCase: Story = { render: () => <Examples initialWorst /> };

export const NoRecommendation: Story = {
  args: { placement: "stacked", recommended: false },
};

const nineOptions = world.requests
  .flatMap(({ options }) => options)
  .filter(
    (option, index, all) =>
      option !== "Write another answer" && all.indexOf(option) === index,
  )
  .slice(0, 8)
  .concat("Write another answer")
  .map((label, index) => ({
    id: label,
    label,
    recommended: index === 4,
    ...(label === "Write another answer" ? { own: true as const } : {}),
  }));

function NarrowOptions({
  largeText = false,
  nine = false,
  phone = false,
}: {
  largeText?: boolean;
  nine?: boolean;
  phone?: boolean;
}) {
  const [open, setOpen] = useState(true);
  const { question } = worstQuestion.data;
  const options = nine
    ? nineOptions
    : worstQuestion.options.map((label, index) => ({
        id: label,
        label,
        recommended: index === 1,
        ...(label === "Write another answer" ? { own: true as const } : {}),
      }));
  const pane = (
    <RequestPane
      words={<h2 className={styles.question}>{question}</h2>}
      flow
      footer={
        <AnswerOptions
          asker={{
            name: world.worstCase.longNonLatinName,
            tint: agent("Harbor")?.tint,
          }}
          options={options}
          variant="stacked"
          showKeys={nine}
        />
      }
    />
  );
  return (
    <div className={largeText ? styles.largeText : styles.narrow}>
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
              title={question}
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

const phoneSizes = {
  phone320: {
    name: "Phone 320",
    styles: { width: "320px", height: "735px" },
    type: "mobile",
  },
  phoneShort: {
    name: "Short screen",
    styles: { width: "667px", height: "375px" },
    type: "mobile",
  },
} as const;

export const NineOptions: Story = {
  render: () => <NarrowOptions nine />,
};
export const At320: Story = {
  parameters: { viewport: { options: phoneSizes } },
  globals: { viewport: { value: "phone320", isRotated: false } },
  render: () => <NarrowOptions />,
};
export const LargeText: Story = {
  ...At320,
  render: () => <NarrowOptions largeText />,
};
export const ShortScreen: Story = {
  parameters: { viewport: { options: phoneSizes } },
  globals: { viewport: { value: "phoneShort", isRotated: false } },
  render: () => <NarrowOptions nine phone />,
};

const emptyOwnOption = {
  id: "own",
  label: "Write another answer",
  own: true as const,
};

export const EmptyWrittenAnswer: Story = {
  render: () => (
    <div className={styles.stage}>
      <Card className={styles.card}>
        <AnswerOptions
          asker="Harbor"
          options={[emptyOwnOption]}
          variant="stacked"
          initialState={{ kind: "editor", option: emptyOwnOption }}
        />
      </Card>
    </div>
  ),
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    const send = canvas.getByRole("button", { name: "Send" });
    const box = canvas.getByRole("textbox");
    await expect(send).toBeDisabled();
    await userEvent.type(box, "   {Enter}");
    await expect(box).toBeVisible();
    await expect(send).toBeDisabled();
    await userEvent.clear(box);
    await userEvent.type(box, "Keep the wording.");
    await expect(send).toBeEnabled();
  },
};
