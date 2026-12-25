"use client";

import { Activity, type ReactNode } from "react";

import { ServerAway } from "./offline-retry";
import type { SignOutState } from "./sign-out-signal";
import { OfflineNotice } from "./state-view";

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
        <ServerAway value={state.offline === "away"}>
          <OfflineNotice onRetry={state.retry} />
        </ServerAway>
      )}
      <Activity mode={state.restoring ? "hidden" : "visible"}>
        {children}
      </Activity>
    </>
  );
}
