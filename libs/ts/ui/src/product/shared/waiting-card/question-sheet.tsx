import { useId, type ReactNode } from "react";
import { DialogFooter } from "../../../primitives/dialog";
import { cx } from "../../../styles/cx";
import styles from "./question-sheet.module.css";

export interface QuestionSheetProps {
  /** A new request ID remounts the content and can replay the arrival fade. */
  id?: string;
  animate?: boolean;
  slim?: boolean;
  title: ReactNode;
  lead?: ReactNode;
  face?: ReactNode;
  children?: ReactNode;
  /** Answer buttons in the desktop reading order. */
  actions?: ReactNode;
  /** An underlined answer beside the buttons. */
  thirdAnswer?: ReactNode;
  /** A form can own the answer buttons and the space above them. */
  footer?: ReactNode;
  className?: string;
}

export function QuestionActions({
  children,
  thirdAnswer,
}: {
  children: ReactNode;
  thirdAnswer?: ReactNode;
}) {
  return (
    <DialogFooter className={styles.actions} data-ends-as-dialog="">
      {children}
      {thirdAnswer != null && (
        <div className={styles.thirdAnswer} data-dialog-footer-aside="">
          {thirdAnswer}
        </div>
      )}
    </DialogFooter>
  );
}

export function QuestionSheet({
  id,
  animate,
  slim,
  title,
  lead,
  face,
  children,
  actions,
  thirdAnswer,
  footer,
  className,
}: QuestionSheetProps) {
  const titleId = useId();
  return (
    <section
      className={cx(styles.sheet, className)}
      data-slim={slim || undefined}
      aria-labelledby={titleId}
    >
      <div
        key={id}
        className={styles.content}
        data-request-arrived={animate || undefined}
      >
        {lead != null && <div className={styles.lead}>{lead}</div>}
        <div className={styles.heading}>
          {face != null && (
            <span className={styles.face} aria-hidden="true">
              {face}
            </span>
          )}
          <h2
            id={titleId}
            dir="auto"
            data-prose=""
            tabIndex={-1}
            data-waiting-title=""
          >
            {title}
          </h2>
        </div>
        {children != null && <div className={styles.body}>{children}</div>}
        {(footer != null || actions != null || thirdAnswer != null) && (
          <div className={styles.footer}>
            {footer}
            {(actions != null || thirdAnswer != null) && (
              <QuestionActions thirdAnswer={thirdAnswer}>
                {actions}
              </QuestionActions>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
