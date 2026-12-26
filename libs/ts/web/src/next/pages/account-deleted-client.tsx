"use client";

import { useTranslations } from "#translator";
import { useActionState, useEffect, useRef, useState } from "react";

import { refusalText } from "../../shell/action-result";
import { consumeDeletedAccountOrgs } from "../../shell/deleted-account-notice";
import { announceSignOut, signOutTarget } from "../../shell/sign-out-signal";
import { DeletedAccountView } from "../../views/account/accounts/sign-in/deleted-account-view";
import type { continueAfterDeletionAction } from "../actions/account-deleted";

export function AccountDeletedClient({
  webBase,
  completedAccountId,
  expectedViewerId,
  deletedProof,
  signUpHref,
  action,
}: {
  webBase: string;
  completedAccountId?: string;
  expectedViewerId?: string;
  deletedProof?: string;
  signUpHref?: string;
  action: typeof continueAfterDeletionAction;
}) {
  const t = useTranslations();
  const { basePath } = signOutTarget(webBase);
  const [organizations, setOrganizations] = useState<readonly string[]>([]);
  const [done, setDone] = useState(Boolean(completedAccountId));
  const consumedRef = useRef(false);

  useEffect(() => {
    if (!completedAccountId || consumedRef.current) return;
    consumedRef.current = true;
    const saved = consumeDeletedAccountOrgs(completedAccountId);
    announceSignOut(basePath);
    // Acknowledge through a route handler so clearing the cookie doesn't rerender this guarded page.
    void fetch(`${basePath}/web/account-deleted`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "X-Lorebay-Request": "1",
      },
      body: JSON.stringify({ accountId: completedAccountId }),
      credentials: "same-origin",
    }).catch(() => {});
    if (saved) {
      queueMicrotask(() => {
        setOrganizations(saved);
      });
    }
  }, [basePath, completedAccountId]);

  const [state, formAction, pending] = useActionState(async () => {
    const result = await action(expectedViewerId, deletedProof);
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
          ? {
              tone: "danger",
              message: refusalText(t, state) ?? state.detail ?? state.code,
            }
          : undefined
      }
      controls={{ action: formAction }}
      onContinue={() => {}}
    />
  );
}
