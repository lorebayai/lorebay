"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { FileTile, type FileTileProps } from "../file-tile";
import { FileStackCard } from ".";
import {
  refundSiblings,
  stackExamples,
  welcomeSibling,
  type StackExampleKey,
} from "./file-stack-card.fixtures";
import styles from "./file-stack-card.stories.module.css";

const meta = {
  title: "Product/Files/FileStackCard",
  component: FileStackCard,
  parameters: { layout: "padded" },
} satisfies Meta<typeof FileStackCard>;

export default meta;
type Story = StoryObj;

const views = [
  ["two", "2 files"],
  ["receipts", "12 files"],
  ["many", "48 files"],
  ["mixed", "Mixed kinds"],
  ["worst", "Worst case"],
] as const;
function Example({
  initial = "receipts",
  phone = false,
  responsive = false,
}: {
  initial?: StackExampleKey;
  phone?: boolean;
  responsive?: boolean;
}) {
  const [view, setView] = useState(initial);
  const [toaster] = useState(() => createToaster());
  const set = stackExamples[view];

  function demoFile(file: FileTileProps): FileTileProps {
    return {
      ...file,
      href: `#file-${encodeURIComponent(file.name)}`,
      onClick: (event) => {
        event.preventDefault();
        toaster(`Opens ${file.name}.`);
      },
    };
  }

  const siblings: readonly FileTileProps[] =
    view === "mixed" ? [welcomeSibling] : refundSiblings;
  const first = siblings[0];
  const stack = (
    <FileStackCard
      key={view}
      {...set}
      files={set.files.map(demoFile)}
      presentation={phone ? "sheet" : responsive ? undefined : "inline"}
      onClick={(event) => {
        if (
          event.target instanceof Element &&
          event.target.closest('a[href="#all-files"]')
        ) {
          event.preventDefault();
          toaster(
            `Opens all ${set.files.length.toLocaleString("en-US")} ${set.name}.`,
          );
        }
      }}
    />
  );

  return (
    <>
      {phone ? (
        <div className={styles.phone}>
          <PhoneStoryShell tab="Home" push={{ back: "T-41", title: "Files" }}>
            <div className={styles.phoneBody}>
              {stack}
              <div className={styles.phoneGrid}>
                {refundSiblings.slice(0, 2).map((file) => (
                  <FileTile {...demoFile(file)} key={file.name} />
                ))}
              </div>
            </div>
          </PhoneStoryShell>
        </div>
      ) : (
        <div className={styles.stage}>
          <SegmentedControl
            aria-label="State"
            value={view}
            onValueChange={(value) => {
              const selected = views.find(([key]) => key === value);
              if (selected) setView(selected[0]);
            }}
          >
            {views.map(([key, label]) => (
              <SegmentedControlItem value={key} key={key}>
                {label}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
          <div className={styles.grid}>
            {first && <FileTile {...demoFile(first)} key={first.name} />}
            {stack}
            {siblings.slice(1).map((file) => (
              <FileTile {...demoFile(file)} key={file.name} />
            ))}
          </div>
        </div>
      )}
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
            <ToastClose />
          </Toast>
        )}
      </ToastRegion>
    </>
  );
}

export const StackedSheets: Story = { render: () => <Example /> };
export const Responsive: Story = { render: () => <Example responsive /> };
export const TwoFiles: Story = { render: () => <Example initial="two" /> };
export const ManyFiles: Story = { render: () => <Example initial="many" /> };
export const MixedKinds: Story = { render: () => <Example initial="mixed" /> };
export const WorstCase: Story = { render: () => <Example initial="worst" /> };
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Example phone />,
};
