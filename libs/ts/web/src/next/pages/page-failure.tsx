"use client";

import { AddressStateView } from "../../shell/not-found/address-state-view";
import { useAppRefresh } from "../../shell/navigation";

/** Renders a page-level load failure that retries in place, keeping client memory intact. */
export function PageFailure({ detail }: { detail?: string }) {
  const refresh = useAppRefresh();
  return <AddressStateView state="error" detail={detail} onRetry={refresh} />;
}
