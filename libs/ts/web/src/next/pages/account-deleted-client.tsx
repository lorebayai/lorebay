"use client";

import { useActionState, useEffect, useRef, useState } from "react";

import { consumeDeletedAccountOrgs } from "../../shell/deleted-account-notice";
import { announceSignOut, signOutTarget } from "../../shell/sign-out-signal";
import { DeletedAccountView } from "../../views/account/accounts/sign-in/deleted-account-view";
import type { continueAfterDeletionAction } from "../actions/account-deleted";

export function AccountDeletedClient({
  webBase,
  completedAccountId,
  expectedViewerId,
  signUpHref,
  action,
}: {
  webBase: string;
  completedAccountId?: string;
  expectedViewerId?: string;
  signUpHref?: string;
  action: typeof continueAfterDeletionAction;
}) {
  const { basePath } = signOutTarget(webBase);
  const [organizations, setOrganizations] = useState<readonly string[]>([]);
  const [done, setDone] = useState(Boolean(completedAccountId));
  const consumedRef = useRef(false);

  useEffect(() => {
    if (!completedAccountId || consumedRef.current) return;
    consumedRef.current = true;
    const saved = consumeDeletedAccountOrgs(completedAccountId);
    if (saved) {
      queueMicrotask(() => {
        setOrganizations(saved);
      });
    }
  }, [completedAccountId]);

  const [state, formAction, pending] = useActionState(async () => {
    const result = await action(expectedViewerId);
    if (result.ok) {
      announceSignOut(basePath);
      setDone(true);
    }
    return result;
  }, null);

  if (done) {
    return (
      <DeletedAccountView
        state="deleted"
        organizations={organizations}
        signUpHref={signUpHref}
      />
    );
  }
  return (
    <DeletedAccountView
      state="other-browser"
      busy={pending}
      notice={
        state && !state.ok
          ? { tone: "danger", message: state.detail ?? state.code }
          : undefined
      }
      controls={{ action: formAction }}
      onContinue={() => {}}
    />
  );
}
