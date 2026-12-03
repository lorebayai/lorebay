import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { HarnessLogo } from "../../agents/harness-logo";
import { agent, person, world } from "../../story-data/world";
import { type Doc } from "./document";
import { ResultReader, type ResultReaderProps } from "./result-reader";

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

const letter = (name: string) => Array.from(name)[0] ?? "";
function ReaderExample({
  initialFileId,
  ...props
}: Omit<ResultReaderProps, "onFileChange" | "fileId"> & {
  initialFileId?: string;
}) {
  const [fileId, setFile] = useState(initialFileId);
  return <ResultReader {...props} fileId={fileId} onFileChange={setFile} />;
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
      first: {
        blockId: "answer4",
        notes: [
          {
            author: harbor.name,
            label: `${harbor.name} asks`,
            words: "Check the user limit before support uses it.",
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
      next: {
        blockId: "answer9",
        label: "Go to answer 9",
        shortLabel: "Answer 9",
        notes: [],
      },
    },
  },
} satisfies Meta<typeof ReaderExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Changes: Story = {};
export const FirstVersion: Story = { args: { version: 1 } };
export const LaterVersion: Story = { args: { version: 3 } };
export const WithComments: Story = {
  args: {
    showComments: true,
    fileComments: [
      {
        author: priya.name,
        date: "Nov 24",
        words: "The user limit matches the plan sheet.",
      },
    ],
  },
};
export const NoFiles: Story = { args: { documents: [] } };
export const UnknownFile: Story = {
  args: { initialFileId: "image", showComments: true },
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
      first: {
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
