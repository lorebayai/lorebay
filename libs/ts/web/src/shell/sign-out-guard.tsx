"use client";

import { Activity, type ReactNode } from "react";

import { AddressStateView } from "./not-found/address-state-view";
import type { SignOutState } from "./sign-out-signal";
import { SignedOutDraft } from "./state-view";

export function SignOutGuard({
  state,
  children,
}: {
  state: SignOutState;
  children: ReactNode;
}) {
  if (state.signedOut) return null;
  const checking = state.restoring || state.checking;
  return (
    <>
      {checking && state.offline ? (
        <AddressStateView
          state={state.offline === "away" ? "error" : "offline"}
          outside="standalone"
          onRetry={state.retry}
        />
      ) : state.checking ? (
        <AddressStateView state="loading" />
      ) : null}
      {state.draftHref && <SignedOutDraft href={state.draftHref} />}
      <Activity mode={checking || state.draftHref ? "hidden" : "visible"}>
        {children}
      </Activity>
    </>
  );
}
