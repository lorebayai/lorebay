"use client";

import { ChevronRight } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { Icon } from "../../../icon";
import { CheckPip, type CheckPipState } from "../check-pips";
import styles from "./check-list-row.module.css";

export type CheckListRowProps = Omit<
  ComponentProps<"button">,
  "children" | "className" | "title" | "type"
> & {
  state: CheckPipState;
  title: string;
  line: ReactNode;
};

/** A check as one phone row that opens its CheckPage. The caller supplies the list item. */
export function CheckListRow({
  state,
  title,
  line,
  ...props
}: CheckListRowProps) {
  return (
    <button type="button" className={styles.root} {...props}>
      <CheckPip state={state} size="md" />
      <span className={styles.text}>
        <span className={styles.title} dir="auto">
          {title}
        </span>
        <span className={styles.line}>{line}</span>
      </span>
      <Icon icon={ChevronRight} className={styles.chevron} />
    </button>
  );
}
