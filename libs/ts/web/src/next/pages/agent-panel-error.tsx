"use client";

import { useTranslations } from "#translator";
import { useSidePanelPhone } from "@lorebay/ui/side-panel";

import { AddressStateView } from "../../shell/not-found/address-state-view";
import { useAppRefresh } from "../../shell/navigation";

export default function AgentPanelError({
  retry,
  reset,
}: {
  retry?: () => void;
  reset?: () => void;
}) {
  const t = useTranslations();
  const refresh = useAppRefresh();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title={t("web.shell.agentPanelError.title")}
      onRetry={retry ?? reset ?? refresh}
    />
  );
}

/** Outage fallback rendered when an SSR agent panel read fails with a temporary error. */
export function AgentPanelFailure({ detail }: { detail?: string }) {
  const t = useTranslations();
  const refresh = useAppRefresh();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title={t("web.shell.agentPanelError.title")}
      detail={detail}
      onRetry={refresh}
    />
  );
}
