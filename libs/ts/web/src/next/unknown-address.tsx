"use client";

import { useAppNavigate } from "../shell/navigation";
import { AddressStateView } from "../shell/not-found/address-state-view";

export function UnknownAddress({
  start,
  outside,
}: {
  start: string;
  outside?: boolean;
}) {
  const navigate = useAppNavigate();
  return (
    <AddressStateView
      state="unknown"
      outside={outside || undefined}
      backHref={start}
      onNavigate={navigate}
    />
  );
}
