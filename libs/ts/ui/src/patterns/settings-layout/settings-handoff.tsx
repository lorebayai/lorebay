import type { LucideIcon } from "lucide-react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { InlineOverflow } from "../../styles/inline-overflow";
import styles from "./settings-layout.module.css";

export type SettingsHandoffProps = {
  icon: LucideIcon;
  message: string;
  backLabel: string;
  onBack: () => void;
  action?: { label: string; onClick: () => void };
};

export function SettingsHandoff({
  icon,
  message,
  backLabel,
  onBack,
  action,
}: SettingsHandoffProps) {
  return (
    <div className={styles.handoff} data-slot="settings-handoff">
      <div className={styles.handoffMessage}>
        <Icon icon={icon} className={styles.handoffMark} />
        <InlineOverflow as="p">{message}</InlineOverflow>
      </div>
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
        <Button
          size="page-action"
          className={styles.handoffButton}
          variant={action ? "secondary" : "primary"}
          onClick={onBack}
        >
          <span className={styles.handoffLabel}>{backLabel}</span>
        </Button>
      </div>
    </div>
  );
}
