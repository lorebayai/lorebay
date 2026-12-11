import type { LucideIcon } from "lucide-react";
import type { MouseEvent } from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { InlineOverflow } from "../../styles/inline-overflow";
import styles from "./settings-layout.module.css";

export type SettingsHandoffProps = {
  icon: LucideIcon;
  message: string;
  action?: { label: string; onClick: () => void };
  /** With no label, the page shows no way back. */
  backLabel?: string;
  /** Makes the way back a link, whose plain click `onBack` can take over. */
  backHref?: string;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

export function SettingsHandoff({
  icon,
  message,
  action,
  backLabel,
  backHref,
  onBack,
}: SettingsHandoffProps) {
  return (
    <div className={styles.handoff} data-slot="settings-handoff">
      <div className={styles.handoffMessage}>
        <Icon icon={icon} className={styles.handoffMark} />
        <InlineOverflow as="p">{message}</InlineOverflow>
      </div>
      {(action || backLabel) && (
        <div className={styles.handoffActions}>
          {action && (
            <Button
              size="page-action"
              variant="primary"
              className={styles.handoffButton}
              onClick={action.onClick}
            >
              <span className={styles.handoffLabel}>{action.label}</span>
            </Button>
          )}
          {backLabel && (
            <Button
              size="page-action"
              className={styles.handoffButton}
              variant={action ? "secondary" : "primary"}
              render={backHref ? <a href={backHref} /> : undefined}
              onClick={(event) => onBack?.(event)}
            >
              <span className={styles.handoffLabel}>{backLabel}</span>
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
