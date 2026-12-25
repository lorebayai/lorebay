import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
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
    label: "ui.knowledge.rowMark.reviewLabel",
    title: "ui.knowledge.rowMark.reviewTitle",
    tone: "info",
  },
  {
    id: "fix",
    label: "ui.knowledge.rowMark.fixLabel",
    title: "ui.knowledge.rowMark.fixTitle",
    tone: "risk",
  },
  {
    id: "new",
    label: "ui.knowledge.rowMark.newLabel",
    title: "ui.knowledge.rowMark.newTitle",
    tone: "info",
  },
] as const;

export function RowMark({ counts }: { counts: MarkCounts }) {
  const t = useTranslations();
  const formats = useFormats();
  const mark = marks.find(({ id }) => counts[id] > 0);
  if (!mark) return null;
  const count = counts[mark.id];
  return (
    <span className={styles.slot}>
      <StateChip
        className={styles.mark}
        data-mark={mark.id}
        tone={mark.tone}
        title={t(mark.title, { number: count, count: formats.number(count) })}
      >
        {t(mark.label)}
      </StateChip>
    </span>
  );
}
