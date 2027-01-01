import { useTranslations } from "#translator";
import { useId, type ReactNode, type Ref } from "react";
import { DialogFooter } from "../../../primitives/dialog";
import { cx } from "../../../styles/cx";
import { AgentMark, type AgentMarkProps } from "../agent-mark";
import styles from "./question-sheet.module.css";

type QuestionAsker = Pick<
  AgentMarkProps,
  "name" | "harness" | "provenance" | "tone"
> & {
  space?: string;
};

export interface QuestionSheetProps {
  /** A new request ID remounts the content and can replay the arrival fade. */
  id?: string;
  animate?: boolean;
  slim?: boolean;
  title: ReactNode;
  /** Gives the figure or quote the strongest type on the card. */
  emphasis?: "figure";
  asker?: QuestionAsker;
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

function AskerLine({ space, ...agent }: QuestionAsker) {
  const t = useTranslations();
  return (
    <div className={styles.asker}>
      <AgentMark {...agent} badge="corner" size="compact" hideName nested />
      <div className={styles.askerText}>
        <span>
          {t.rich("ui.shared.questionSheet.asks", {
            name: agent.name,
            agent: (name) => (
              <strong>
                <bdi>{name}</bdi>
              </strong>
            ),
          })}
        </span>
        {space && <bdi className={styles.space}>{space}</bdi>}
      </div>
    </div>
  );
}

export function QuestionSheet({
  id,
  animate,
  slim,
  title,
  emphasis,
  asker,
  lead,
  face,
  children,
  actions,
  thirdAnswer,
  footer,
  className,
  ref,
}: QuestionSheetProps & { ref?: Ref<HTMLElement> }) {
  const titleId = useId();
  return (
    <section
      ref={ref}
      className={cx(styles.sheet, className)}
      data-slim={slim || undefined}
      data-emphasis={emphasis}
      aria-labelledby={titleId}
    >
      <div
        key={id}
        className={styles.content}
        data-request-arrived={animate || undefined}
      >
        <header className={styles.header}>
          {asker && <AskerLine {...asker} />}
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
        </header>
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
