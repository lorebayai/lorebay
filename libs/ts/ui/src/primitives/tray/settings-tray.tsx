import { Card, type CardProps } from "../card";
import type { LucideIcon } from "lucide-react";
import { useId, type ReactNode } from "react";
import { cx } from "../../styles/cx";
import styles from "./settings-tray.module.css";

export function SettingsTray(props: {
  heading?: ReactNode;
  description?: string;
  icon?: LucideIcon;
  children: ReactNode;
  actions?: ReactNode;
  cardClassName?: string;
  cardSize?: CardProps["size"];
  trayClassName?: string;
}) {
  const {
    heading,
    description,
    children,
    actions,
    cardClassName,
    cardSize,
    trayClassName,
  } = props;
  const titleId = useId();
  const descriptionId = description ? `${titleId}-description` : undefined;
  const hasHeader = heading != null || actions != null || description != null;
  return (
    <section
      aria-labelledby={heading != null ? titleId : undefined}
      aria-describedby={descriptionId}
      className={cx(styles.section, trayClassName)}
    >
      {hasHeader && (
        <header className={styles.header}>
          <div className={styles.headerCopy}>
            {heading != null && (
              <h2 id={titleId} className={styles.heading}>
                {heading}
              </h2>
            )}
            {description != null && (
              <p id={descriptionId} className={styles.description}>
                {description}
              </p>
            )}
          </div>
          {actions != null && <div className={styles.actions}>{actions}</div>}
        </header>
      )}
      <Card className={cx(styles.card, cardClassName)} size={cardSize}>
        {children}
      </Card>
    </section>
  );
}
