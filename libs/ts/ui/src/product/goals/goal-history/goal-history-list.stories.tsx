import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { PageHeader } from "../../../patterns/page-header";
import { GoalHistoryList, type GoalHistoryChapter } from "./goal-history-list";

const meta = { title: "Product/Goals/GoalHistoryList" } satisfies Meta;
export default meta;
type Story = StoryObj;

const chapter: GoalHistoryChapter = {
  id: "nov24",
  dates: "Nov 24–25",
  title: "Crew FAQ and emails are ready for review",
  summary: "Quill · 1 result, 1 question",
  actor: { kind: "agent", agent: { name: "Quill", harness: "Codex" } },
  href: "#nov24",
  result: {
    label: "Crew FAQ, version 2",
    preview: {
      kind: "md",
      head: "Crew FAQ",
      lines: ["Crew 25 users", "Fleet 26+ users"],
    },
  },
  events: [
    {
      id: "event",
      time: "Nov 24",
      actor: { kind: "person", person: { name: "Elena Ortiz", initial: "E" } },
      text: "Saved terms, version 2",
      href: "#event",
    },
  ],
};

function Example({
  selected,
  long = false,
  empty = false,
}: {
  selected?: string;
  long?: boolean;
  empty?: boolean;
}) {
  const [active, setActive] = useState(selected);
  const [receipt, setReceipt] = useState("");
  const recent = long
    ? [
        {
          ...chapter,
          title:
            "Kundendienstvereinbarungsdokumentationsfreigabe · إرشادات الإطلاق العالمية",
        },
      ]
    : [chapter];
  return (
    <main>
      <PageHeader title="Crew launch" />
      <GoalHistoryList
        count={empty ? "0 chapters" : "2 chapters"}
        recent={empty ? [] : recent}
        earlier={
          empty
            ? []
            : [
                {
                  month: "October",
                  label: "1 chapter",
                  chapters: [
                    {
                      ...chapter,
                      id: "oct30",
                      title: "The launch starts with three checks",
                    },
                  ],
                },
              ]
        }
        selected={active}
        onSelect={setActive}
        onCopyChapter={(href) => {
          setReceipt(`Link copied: ${href}`);
        }}
      />
      <p role="status">{receipt}</p>
    </main>
  );
}

export const Chapters: Story = { render: () => <Example /> };
export const Expanded: Story = { render: () => <Example selected="nov24" /> };
export const Earlier: Story = { render: () => <Example selected="oct30" /> };
export const Empty: Story = { render: () => <Example empty /> };
export const LongLabels: Story = {
  render: () => <Example long selected="nov24" />,
};
