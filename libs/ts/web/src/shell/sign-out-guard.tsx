"use client";

import { Activity, type ReactNode } from "react";

import { AddressStateView } from "./not-found/address-state-view";
import type { SignOutState } from "./sign-out-signal";

export function SignOutGuard({
  state,
  children,
}: {
  state: SignOutState;
  children: ReactNode;
}) {
  if (state.signedOut) return null;
  return (
    <>
      {state.restoring && state.offline && (
        <AddressStateView
          state={state.offline === "away" ? "error" : "offline"}
          outside="standalone"
          onRetry={state.retry}
        />
      )}
      <Activity mode={state.restoring ? "hidden" : "visible"}>
        {children}
      </Activity>
    </>
  );
}
