"use client";

import { usePathname } from "next/navigation";
import { useContext, useLayoutEffect } from "react";

import { useAppNavigate } from "../shell/navigation";
import { AddressStateView } from "../shell/not-found/address-state-view";
import { UnavailablePage } from "./layouts/current-namespace";

export function UnknownAddress({
  start,
  outside,
}: {
  start: string;
  outside?: "standalone";
}) {
  const navigate = useAppNavigate();
  const path = usePathname();
  const markUnavailable = useContext(UnavailablePage);
  useLayoutEffect(() => markUnavailable?.(path), [path, markUnavailable]);
  return (
    <AddressStateView
      state="unknown"
      outside={outside}
      onBack={() => {
        navigate(start);
      }}
    />
  );
}
