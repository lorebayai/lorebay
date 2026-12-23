"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";

import { AddressStateView } from "../../shell/not-found/address-state-view";
import { useAppRefresh } from "../../shell/navigation";

export default function TaskPanelError({
  retry,
  reset,
}: {
  retry?: () => void;
  reset?: () => void;
}) {
  const refresh = useAppRefresh();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title="This task didn’t load"
      onRetry={retry ?? reset ?? refresh}
    />
  );
}

export function TaskPanelFailure({ detail }: { detail?: string }) {
  const refresh = useAppRefresh();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title="This task didn’t load"
      detail={detail}
      onRetry={refresh}
    />
  );
}
