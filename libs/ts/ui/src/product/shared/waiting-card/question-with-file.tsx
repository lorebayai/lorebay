import type { ReactNode } from "react";
import { QuestionSheet, type QuestionSheetProps } from "./question-sheet";
import styles from "./question-sheet.module.css";

export interface QuestionWithFileProps {
  file: ReactNode;
  /** Insets a short preview at its natural height on phones. */
  insetFile?: boolean;
  question: Omit<QuestionSheetProps, "face" | "slim">;
}

export function QuestionWithFile({
  file,
  insetFile,
  question,
}: QuestionWithFileProps) {
  return (
    <div className={styles.fileLayout}>
      <div className={styles.fileColumns}>
        <div className={styles.file} data-inset={insetFile || undefined}>
          {file}
        </div>
        <QuestionSheet {...question} />
      </div>
    </div>
  );
}
