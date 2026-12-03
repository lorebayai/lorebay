import { StateChip } from "../../../primitives/state-chip";
import styles from "./row-mark.module.css";

export interface MarkCounts {
  review: number;
  fix: number;
  new: number;
}

const marks = [
  {
    id: "review",
    label: "Review",
    singular: "change waiting on you",
    plural: "changes waiting on you",
    tone: "info",
  },
  {
    id: "fix",
    label: "Fix",
    singular: "entry to fix",
    plural: "entries to fix",
    tone: "risk",
  },
  {
    id: "new",
    label: "New",
    singular: "new since you looked",
    plural: "new since you looked",
    tone: "info",
  },
] as const;

export function RowMark({ counts }: { counts: MarkCounts }) {
  const mark = marks.find(({ id }) => counts[id] > 0);
  if (!mark) return null;
  const count = counts[mark.id];
  return (
    <span className={styles.slot}>
      <StateChip
        className={styles.mark}
        data-mark={mark.id}
        tone={mark.tone}
        title={`${String(count)} ${count === 1 ? mark.singular : mark.plural}`}
      >
        {mark.label}
      </StateChip>
    </span>
  );
}
