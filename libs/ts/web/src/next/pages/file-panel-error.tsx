"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";

import { AddressStateView } from "../../shell/not-found/address-state-view";
import { useAppRefresh } from "../../shell/navigation";

export default function FilePanelError({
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
      title="This file didn’t load"
      onRetry={retry ?? reset ?? refresh}
    />
  );
}

export function FilePanelFailure({ detail }: { detail?: string }) {
  const refresh = useAppRefresh();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title="This file didn’t load"
      detail={detail}
      onRetry={refresh}
    />
  );
}
