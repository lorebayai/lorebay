"use client";

import { useAppNavigate } from "../shell/navigation";
import { AddressStateView } from "../shell/not-found/address-state-view";

export function UnknownAddress({
  start,
  isHome,
  outside,
}: {
  start: string;
  isHome?: boolean;
  outside?: boolean;
}) {
  const navigate = useAppNavigate();
  return (
    <AddressStateView
      state="unknown"
      outside={outside || undefined}
      backHref={start}
      backIsHome={isHome}
      onNavigate={navigate}
    />
  );
}
