"use client";

import { AddressStateView } from "../../shell/not-found/address-state-view";
import { useAppRefresh } from "../../shell/navigation";

/** Renders a load failure that retries in place, keeping client memory intact. */
export function PageFailure({
  detail,
  outside,
}: {
  detail?: string;
  outside?: boolean | "decision" | "standalone";
}) {
  const refresh = useAppRefresh();
  return (
    <AddressStateView
      state="error"
      outside={outside}
      detail={detail}
      onRetry={refresh}
    />
  );
}
