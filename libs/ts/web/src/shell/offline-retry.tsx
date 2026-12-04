"use client";

import { Button } from "@lorebay/ui/button";
import css from "./state-view.module.css";

export function OfflineRetry({ onRetry }: { onRetry?: () => void }) {
  function reload() {
    window.location.reload();
  }
  return (
    <Button
      className={css.offlineRetry}
      variant="secondary"
      size="sm"
      onClick={onRetry ?? reload}
    >
      Try again
    </Button>
  );
}
