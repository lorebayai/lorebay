"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { useRouter } from "next/navigation";

import { AddressStateView } from "../../shell/not-found/address-state-view";

/** Client error boundary view rendered inside the `@panel` agent overlay. */
export default function AgentPanelError({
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
      title="This agent didn’t load"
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

/** Outage fallback rendered when an SSR agent panel read fails with a temporary error. */
export function AgentPanelFailure({ detail }: { detail?: string }) {
  const router = useRouter();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title="This agent didn’t load"
      detail={detail}
      onRetry={() => {
        router.refresh();
      }}
    />
  );
}
