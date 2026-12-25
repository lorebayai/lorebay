import { useTranslations } from "#translator";
import { Check, Hand } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { Link } from "../../../primitives/link";
import { cx } from "../../../styles/cx";
import styles from "./waiting-card.module.css";

export interface WaitingAction {
  id: string;
  actor?: ReactNode;
  lead?: ReactNode;
  title: ReactNode;
  heading: string;
  /** Offered rather than asked: the card draws no icon. */
  offer?: boolean;
  settled?: boolean;
  short: ReactNode;
  openLabel: string;
  openDirect?: () => void;
  copyText?: string;
  detail?: ReactNode;
  figure?: ReactNode;
  actions: ReactNode;
  hint?: ReactNode;
  subtitle?: ReactNode;
}

export function WaitingNotice({
  heading,
  label = heading,
  children,
}: {
  heading: string;
  /** Names the region where another card on the page has the same heading. */
  label?: string;
  children: ReactNode;
}) {
  return (
    <section className={styles.card} aria-label={label} data-waiting-card="">
      <p className={styles.heading}>{heading}</p>
      {children}
    </section>
  );
}

export interface DecisionReceipt {
  text: string;
  onUndo?: () => void;
}

interface WaitingBodyProps {
  action: WaitingAction;
  pager?: ReactNode;
  animate?: boolean;
}

export function WaitingBody({ action, pager, animate }: WaitingBodyProps) {
  return (
    <div className={styles.body} data-request-arrived={animate || undefined}>
      {(action.lead || pager) && (
        <div className={styles.lead}>
          {action.lead && action.actor}
          {action.lead && (
            <span className={styles.actorName}>{action.lead}</span>
          )}
          {pager}
        </div>
      )}
      <div className={styles.words}>
        {action.figure && (
          <div className={styles.figure} dir="auto">
            {action.figure}
          </div>
        )}
        {action.title && (
          <h2 tabIndex={-1} data-waiting-title="" dir="auto">
            {action.title}
          </h2>
        )}
        {action.detail && <div className={styles.detail}>{action.detail}</div>}
      </div>
      <WaitingActions action={action} />
    </div>
  );
}

interface WaitingActionsProps {
  action: Pick<WaitingAction, "actions" | "hint">;
  animate?: boolean;
  phone?: boolean;
}

export function WaitingHint({ children }: { children: ReactNode }) {
  return children ? <p className={styles.hint}>{children}</p> : null;
}

export function WaitingActions({
  action,
  animate,
  phone,
}: WaitingActionsProps) {
  return (
    <>
      <div
        className={styles.actions}
        data-phone={phone || undefined}
        data-request-arrived={animate || undefined}
      >
        {action.actions}
      </div>
      <WaitingHint>{action.hint}</WaitingHint>
    </>
  );
}

export function Receipt({ receipt }: { receipt: DecisionReceipt }) {
  const t = useTranslations();
  return (
    <div className={styles.receipt}>
      <Icon icon={Check} />
      <span role="status" tabIndex={-1} data-decision-receipt="">
        {receipt.text}
      </span>
      {receipt.onUndo && (
        <Link
          className={styles.undo}
          render={<button type="button" />}
          onClick={receipt.onUndo}
        >
          {t("ui.shared.waitingCard.undo")}
        </Link>
      )}
    </div>
  );
}

export interface WaitingCardProps {
  action?: WaitingAction;
  receipt?: DecisionReceipt;
  pager?: ReactNode;
  animate?: boolean;
  variant?: "card" | "bar";
  className?: string;
}

export function WaitingCard({
  action,
  receipt,
  pager,
  animate,
  variant = "card",
  className,
}: WaitingCardProps) {
  if (!action && !receipt) return null;
  return (
    <div className={cx(styles.rail, className)}>
      {action && (
        <section
          className={styles.card}
          aria-label={action.heading}
          data-waiting-card=""
          data-variant={variant}
        >
          {variant === "bar" ? (
            <>
              {action.actor}
              <p className={styles.summary}>
                <strong>{action.short}</strong>
                <small>{action.subtitle ?? action.heading}</small>
              </p>
              {action.actions}
            </>
          ) : (
            <>
              <p className={styles.heading}>
                {!action.offer && (
                  <>
                    <Icon icon={action.settled ? Check : Hand} />{" "}
                  </>
                )}
                {action.heading}
              </p>
              <WaitingBody
                key={action.id}
                action={action}
                pager={pager}
                animate={animate}
              />
            </>
          )}
        </section>
      )}
      {receipt && <Receipt receipt={receipt} />}
    </div>
  );
}
