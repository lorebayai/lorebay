"use client";

import { useTranslations } from "#translator";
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
  const t = useTranslations();
  const refresh = useAppRefresh();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title={t("web.spaces.filePanelError.title")}
      onRetry={retry ?? reset ?? refresh}
    />
  );
}

export function FilePanelFailure({ detail }: { detail?: string }) {
  const t = useTranslations();
  const refresh = useAppRefresh();
  return (
    <AddressStateView
      state="error"
      headingLevel={2}
      phone={useSidePanelPhone()}
      title={t("web.spaces.filePanelError.title")}
      detail={detail}
      onRetry={refresh}
    />
  );
}
