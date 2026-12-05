"use client";

import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Monitor } from "lucide-react";
import { followRouteLink } from "./route-navigation";
import styles from "./computer-handoff.module.css";

export function ComputerHandoff({
  message,
  keepWordsTogether,
  back,
}: {
  message: string;
  keepWordsTogether?: boolean;
  back?: {
    href: string;
    label: string;
    onBack?: () => void;
    onNavigate?: (href: string) => void;
  };
}) {
  return (
    <div
      className={styles.handoff}
      data-slot="settings-handoff"
      data-keep-words={keepWordsTogether || undefined}
    >
      <div className={styles.message}>
        <Icon icon={Monitor} className={styles.mark} />
        <p>{message}</p>
      </div>
      {back && (
        <Button
          className={styles.back}
          size="page-action"
          variant="primary"
          render={back.onBack ? undefined : <a href={back.href} />}
          onClick={(event) => {
            if (back.onBack) back.onBack();
            else followRouteLink(event, back.href, back.onNavigate);
          }}
        >
          <span className={styles.label}>{back.label}</span>
        </Button>
      )}
    </div>
  );
}
