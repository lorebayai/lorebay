import type { Decorator } from "@storybook/react-vite";
import { useState } from "react";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import {
  enlargedFrame,
  fixture,
  sharedFrame,
} from "../shared/shared-parts.story-harness";
import { agent, person, world } from "../story-data/world";
import type { ProvenanceFact } from "./byline";
import type { TrailItem } from "./column";
import styles from "./library.story-harness.module.css";

export { enlargedFrame, sharedFrame };

export const narrowViewport = {
  viewport: { value: "phoneNarrow", isRotated: false },
};

export const narrowOptions = {
  viewport: {
    options: {
      phoneNarrow: {
        name: "Narrow phone",
        styles: { width: "320px", height: "720px" },
        type: "mobile",
      },
    },
  },
};

export const paneFrame: Decorator = (Story, context) => (
  <main className={styles.frame}>
    <VisuallyHidden render={<h1 />}>{context.name}</VisuallyHidden>
    <div className={styles.pane}>
      <Story />
    </div>
  </main>
);

export const narrowFrame: Decorator = (Story) => (
  <div className={styles.narrow}>
    <Story />
  </div>
);

export const entry = fixture(world.knowledge.find(({ by }) => by === "Quill"));
export const reference = fixture(
  world.knowledge.find(({ state }) => state === "Current"),
);
export const quill = fixture(agent(entry.by));
export const approver = fixture(person(reference.by));
export const sponsor = fixture(person(quill.sponsor));
export const longName = world.worstCase.longNonLatinName;
export const longWord = "uninterrupted".repeat(8);
export const longTitle = `${longName} ${longWord}`.slice(0, 60);
export const longSummary = `${longName} ${longWord}`.slice(0, 120);
export const daily = [1, 3, 0, 4, 3, 1, 1, 0, 1, 2, 3, 3, 4, 3];

export const approvedBy: ProvenanceFact = {
  name: approver.name,
  initials: approver.initial,
  date: reference.updated,
};

export const writtenBy: ProvenanceFact = {
  name: quill.name,
  harness: quill.vendor,
  date: "Nov 12",
  forWhom: { name: sponsor.name, initials: sponsor.initial },
};

export const pricing: TrailItem = {
  kind: "folder",
  id: "pricing",
  name: "Pricing",
  hue: "pricing",
  total: 12,
  counts: { review: 4, fix: 1, new: 2 },
};

export const items: TrailItem[] = [
  pricing,
  {
    kind: "entry",
    id: "crew-plan-limits",
    name: entry.title,
    counts: { review: 3, fix: 0, new: 1 },
  },
  {
    kind: "entry",
    id: "vendor-list",
    name: reference.title,
    counts: { review: 0, fix: 1, new: 1 },
  },
];

export function LibraryDemo({
  render,
}: {
  render: (state: string, onAction: (text: string) => void) => React.ReactNode;
}) {
  const [receipt, setReceipt] = useState("");
  return (
    <>
      {render(receipt, setReceipt)}
      {receipt && (
        <p role="status" className={styles.receipt}>
          {receipt}
        </p>
      )}
    </>
  );
}
