import type { Meta, StoryObj } from "@storybook/react-vite";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { HarnessLogo } from "../../agents/harness-logo";
import { agent, person, world } from "../../story-data/world";
import { type Doc } from "./document";
import { ResultReader, type ResultReaderProps } from "./result-reader";
import styles from "./result-reader.stories.module.css";

const harbor = agent("Harbor");
const priya = person("Priya Nair");
if (!harbor || !priya)
  throw new Error(
    "The result reader needs the agent and person who reviewed the FAQ.",
  );
const tint = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const faq: Doc = {
  id: "faq",
  name: "crew-faq.md",
  title: "Crew FAQ",
  pages: [
    [
      { id: "title", kind: "title", text: "Crew FAQ" },
      { id: "lead", kind: "lead", text: "Plan limits and support." },
      {
        id: "answer4",
        kind: "answer",
        n: 4,
        ask: "How many people can use Crew?",
        text: ["Up to ", { was: "20", now: "25" }, " people."],
      },
      {
        id: "answer5",
        kind: "answer",
        n: 5,
        ask: "Can two technicians share a login?",
        text: "No. Each person signs in.",
      },
      {
        id: "answer9",
        kind: "answer",
        n: 9,
        ask: "Does Crew include phone support?",
        text: [{ was: "Yes.", now: "Phone support comes with Fleet." }],
      },
    ],
  ],
};

const email: Doc = {
  id: "email",
  name: "launch-email.md",
  title: "Launch email",
  pages: [
    [
      { id: "title", kind: "title", text: "Introducing Crew" },
      { id: "lead", kind: "lead", text: "Crew serves teams of up to 25." },
    ],
  ],
};

const plans: Doc = {
  id: "plans",
  name: "crew-plans.md",
  title: "Plans and limits",
  pages: [
    [
      { id: "title", kind: "title", text: "Plans and limits" },
      {
        id: "limits",
        kind: "table",
        head: ["Feature", "Crew", "Fleet", "Fleet Plus", "Notes"],
        rows: [
          [
            "Users",
            ["Up to ", { was: "20", now: "25" }],
            "Up to 250",
            "Unlimited",
            "Contractors count as users on every plan",
          ],
          [
            "Support",
            "Email",
            "Email and phone",
            "Email, phone and a named contact",
            "Phone hours follow the account's time zone",
          ],
          [
            "Best for",
            "One team, one area",
            "Several teams",
            "A whole company",
            "Larger teams move up when they pass their limit",
          ],
        ],
      },
    ],
  ],
};

const letter = (name: string) => Array.from(name)[0] ?? "";
function ReaderExample({
  initialFileId,
  ...props
}: Omit<ResultReaderProps, "fileId"> & { initialFileId?: string }) {
  return <ResultReader {...props} fileId={initialFileId} />;
}

const meta = {
  title: "Product/Tasks/ResultReader",
  component: ReaderExample,
  args: {
    version: 2,
    phone: false,
    documents: [faq, email],
    renderAuthor: (name) =>
      name === harbor.name ? (
        <Tile
          size="xs"
          tone={tint[harbor.tint]}
          letter={letter(name)}
          aria-hidden="true"
        />
      ) : (
        <Avatar size="xs" aria-hidden="true">
          <AvatarFallback>{letter(name)}</AvatarFallback>
        </Avatar>
      ),
    renderName: (label) =>
      label.startsWith(harbor.name) ? (
        <>
          {harbor.name}{" "}
          <HarnessLogo harness={harbor.harness} presentation="nested" />
          {label.slice(harbor.name.length)}
        </>
      ) : (
        label
      ),
    reading: {
      fileId: faq.id,
      places: [
        {
          fileId: faq.id,
          blockId: "answer4",
          notes: [
            {
              author: harbor.name,
              label: `${harbor.name} asks`,
              words:
                "Is 25 the right user limit? I took it from the plan sheet.",
              age: "1 day ago",
            },
            {
              author: priya.name,
              label: priya.name,
              words: "Answer 4 still says 20 users.",
              date: "Version 1, Nov 20",
              sinceVersion: 2,
            },
          ],
        },
        {
          fileId: faq.id,
          blockId: "answer9",
          notes: [
            {
              author: harbor.name,
              label: `${harbor.name} asks`,
              words:
                "Answer 9 depends on the phone-support change. Is that change final?",
              age: "1 day ago",
            },
          ],
        },
      ],
    },
  },
} satisfies Meta<typeof ReaderExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Changes: Story = {};
export const FirstVersion: Story = { args: { version: 1 } };
export const LaterVersion: Story = { args: { version: 3 } };
export const ReadingWithTwoAsks: Story = {
  name: "Reading with two asks",
  args: { lineInBar: true },
  parameters: { layout: "padded" },
};
export const NarrowColumn: Story = {
  name: "Narrow column",
  args: { lineInBar: true },
  render: (args) => (
    <div className={styles.narrow}>
      <ReaderExample {...args} />
    </div>
  ),
};
export const WideTable: Story = {
  name: "Wide table",
  args: {
    documents: [plans],
    reading: undefined,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const NoFiles: Story = { args: { documents: [] } };
export const UnknownFile: Story = {
  args: { initialFileId: "image" },
};
export const Phone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const LongNameOnPhone: Story = {
  ...Phone,
  args: {
    ...Phone.args,
    reading: {
      fileId: faq.id,
      places: [
        {
          fileId: faq.id,
          blockId: "answer4",
          notes: [
            {
              author: world.worstCase.longNonLatinName,
              label: world.worstCase.longNonLatinName,
              words:
                "Confirm the user limit before publishing the Crew answer in the Help Center.",
            },
          ],
        },
      ],
    },
  },
};

export const Unchanged: Story = { args: { documents: [email] } };
export const HiddenText: Story = {
  args: {
    warning: () => (
      <details>
        <summary>1 HTML comment</summary>
        <p>Check launch timing with Support before sending.</p>
      </details>
    ),
  },
};

const arabic: Doc = {
  id: "arabic",
  name: "refund-review.md",
  title: "مراجعة سياسة الاسترداد",
  pages: [
    [
      { id: "title", kind: "title", text: "مراجعة سياسة الاسترداد" },
      {
        id: "lead",
        kind: "lead",
        text: "راجعت ليلى الطلب #4821 وأعادت $640 إلى العميل.",
      },
      { id: "heading", kind: "heading", text: "ما تغير هذا الأسبوع؟" },
      {
        id: "answer",
        kind: "answer",
        n: 1,
        ask: "هل نعيد مبلغ $640 ضمن المهمة T-41؟",
        text: [{ was: "لا.", now: "نعم، بعد موافقة قائد الفريق." }],
      },
      {
        id: "english",
        kind: "text",
        text: "Dana approved the $640 refund for #4821.",
      },
      {
        id: "list",
        kind: "list",
        items: ["راجع المهمة T-41.", "Check the returns terms."],
      },
      { id: "field", kind: "field", label: "الطلب", text: "#4821" },
      {
        id: "table",
        kind: "table",
        head: ["الطلب", "المبلغ"],
        rows: [["#4821", "$640"]],
      },
      {
        id: "code",
        kind: "text",
        pre: true,
        text: "refund --order 4821 --amount 640",
      },
    ],
  ],
};

export const RightToLeft: Story = {
  tags: ["rtl"],
  args: { documents: [arabic], version: 1, reading: undefined },
};

export const RightToLeftPhone: Story = {
  ...RightToLeft,
  args: { ...RightToLeft.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
