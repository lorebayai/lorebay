import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Button } from "../../primitives/button";
import {
  NewItemsPill,
  type NewItemsPillProps,
  type NewItemsRow,
} from "./new-items-pill";

const rows: NewItemsRow[] = [
  "Refunds batch 3",
  "Interview follow-up emails",
  "Refunds batch 4",
  "Book story review calls",
  "Support macros",
  "Crew launch preview",
  "Partner FAQ",
  "Refund email macros",
].map((title) => ({
  id: title,
  content: <p style={{ paddingBlock: 12, margin: 0 }}>{title}</p>,
}));

function Example({
  size,
  count = 3,
}: Pick<NewItemsPillProps, "size"> & { count?: number }) {
  const [arriving, setArriving] = useState(false);
  const [secondBatch, setSecondBatch] = useState(false);
  const [promoted, setPromoted] = useState(false);
  const titles = ["Holiday returns", "Escalation list", "Refund audit"];
  const arrivals = Array.from({ length: count }, (_, index) => ({
    id: String(index),
    content: (
      <p style={{ paddingBlock: 12, margin: 0, overflowWrap: "anywhere" }}>
        {titles[index] ??
          `Refunds for Müller GmbH · September ${String(index + 1)}`}
      </p>
    ),
  }));

  const laterRows = [
    { id: "shipping", content: <p>Shipping notice</p> },
    { id: "returns", content: <p>Return policy updated</p> },
  ];
  const incoming = [
    ...(secondBatch ? laterRows : []),
    ...(arriving && !promoted ? arrivals : []),
  ];

  return (
    <main>
      <Button
        onClick={() => {
          setArriving(true);
        }}
        disabled={arriving}
        style={{ marginBlockEnd: 12 }}
      >
        {count} arrive
      </Button>
      {arriving && count === 3 && (
        <>
          <Button
            disabled={secondBatch}
            onClick={() => {
              setSecondBatch(true);
            }}
          >
            2 more arrive
          </Button>
          <Button
            disabled={promoted}
            onClick={() => {
              setPromoted(true);
            }}
          >
            Move first batch to list
          </Button>
        </>
      )}
      <NewItemsPill
        label="Recent changes"
        size={size}
        rows={promoted ? [...arrivals, ...rows] : rows}
        arrivals={incoming}
      />
    </main>
  );
}

const meta = {
  title: "Patterns/NewItemsPill",
  component: Example,
} satisfies Meta<typeof Example>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Pill: Story = {};
export const Phone: Story = {
  args: { size: "tall" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const LargeBatch: Story = { args: { count: 100 } };
