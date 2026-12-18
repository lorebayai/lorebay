"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { useRouter } from "next/navigation";

import { AddressStateView } from "../../shell/not-found/address-state-view";

export default function FilePanelError({
  retry,
  reset,
}: {
  retry?: () => void;
  reset?: () => void;
}) {
  const router = useRouter();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title="This file didn’t load"
      onRetry={
        retry ??
        reset ??
        (() => {
          router.refresh();
        })
      }
    />
  );
}

export function FilePanelFailure({ detail }: { detail?: string }) {
  const router = useRouter();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title="This file didn’t load"
      detail={detail}
      onRetry={() => {
        router.refresh();
      }}
    />
  );
}
