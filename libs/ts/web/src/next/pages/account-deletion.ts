"use client";

import { useTranslations } from "#translator";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { useSearchParams } from "next/navigation";
import {
  isRedirectError,
  type RedirectError,
} from "next/dist/client/components/redirect-error";
import type { DeleteAccount } from "../../views/account/accounts/profile/model";
import { routePath } from "../../routes";
import { deleteAccountAction } from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import {
  consumeDeletedAccountOrgs,
  saveDeletedAccountOrgs,
} from "../../shell/deleted-account-notice";
import { useFrameSessionLeave } from "../../shell/frame-context";
import {
  clearResumesWhere,
  dropResume,
  freshSignInUrl,
  pruneResumes,
  readResume,
  saveResume,
  stripResumeParam,
  type ResumeEntryBase,
} from "../../shell/resume";
import { signOutTarget } from "../../shell/sign-out-signal";

export type DeleteAccountResume = ResumeEntryBase & {
  readonly action: "delete-account";
  readonly viewerId: string;
  readonly confirm: string;
};

function isAccountDeletedRedirect(
  error: RedirectError,
  basePath: string,
): boolean {
  const rawUrl = error.digest.split(";").slice(2, -2).join(";");
  if (!rawUrl) return false;
  try {
    const target = new URL(rawUrl, window.location.origin);
    const expectedPath = `${basePath.replace(/\/+$/u, "")}${routePath("account_deleted")}`;
    return (
      target.origin === window.location.origin &&
      target.pathname === expectedPath
    );
  } catch {
    return false;
  }
}

export function isDeleteAccountResume(
  raw: unknown,
  expectedKey: string,
): raw is DeleteAccountResume {
  if (!raw || typeof raw !== "object") return false;
  const entry = raw as Record<string, unknown>;
  return (
    entry.action === "delete-account" &&
    entry.key === expectedKey &&
    typeof entry.viewerId === "string" &&
    typeof entry.confirm === "string" &&
    typeof entry.made === "number"
  );
}

function isDeletionOrEmailResume(
  raw: unknown,
  key: string,
): raw is DeleteAccountResume | ResumeEntryBase {
  if (isDeleteAccountResume(raw, key)) return true;
  if (!raw || typeof raw !== "object") return false;
  const entry = raw as Partial<ResumeEntryBase>;
  return (
    entry.action === "change-email" &&
    entry.key === key &&
    typeof entry.made === "number"
  );
}

export function useAccountDeletion({
  viewerId,
  returnPath,
  initialDeletion,
  webBase,
  submittingRef,
  onOpen,
}: {
  viewerId: string;
  returnPath: string;
  initialDeletion?: DeleteAccount;
  webBase: string;
  submittingRef: RefObject<boolean>;
  onOpen?: () => void;
}) {
  const t = useTranslations();
  const resumeParam = useSearchParams().get("resume");
  const leaveFrameSession = useFrameSessionLeave();
  const pendingDeleteRetry = useRef<{
    confirm: string;
    key: string;
    resumed: boolean;
  } | null>(null);
  const resumedKeyRef = useRef<string | null>(null);
  const [deleteError, setDeleteError] = useState<string>();
  const [deleting, setDeleting] = useState(false);
  const clearHeldDeletion = useCallback(() => {
    clearResumesWhere((raw) => {
      if (typeof raw !== "object" || raw === null) return false;
      const entry = raw as Partial<DeleteAccountResume>;
      return entry.action === "delete-account" && entry.viewerId === viewerId;
    });
    pendingDeleteRetry.current = null;
    resumedKeyRef.current = null;
    stripResumeParam();
  }, [viewerId]);

  const sendDeletion = useCallback(
    (
      confirm: string,
      idempotencyKey: string,
      resumed: boolean,
      webBase: string,
      deletion: DeleteAccount | undefined,
    ) => {
      if (submittingRef.current) return;
      submittingRef.current = true;
      setDeleting(true);
      setDeleteError(undefined);
      // Keep the organization names before deletion revokes the session.
      saveDeletedAccountOrgs({
        accountId: viewerId,
        organizations: (deletion?.organizations ?? []).map(({ id, name }) => ({
          id,
          name,
        })),
      });
      // Hold the frame's sign-out reload so a 401 from the revoked session can't cancel navigation to Account deleted.
      const restoreSession = leaveFrameSession();
      void networkResult(() =>
        deleteAccountAction({
          viewerId,
          idempotencyKey,
          returnPath,
          confirm,
        }),
      )
        .then((result) => {
          restoreSession();
          if (result.ok) {
            clearHeldDeletion();
            return;
          }
          consumeDeletedAccountOrgs(viewerId);
          if (result.code === "session.fresh_sign_in_required") {
            if (resumed) {
              clearHeldDeletion();
              onOpen?.();
              setDeleteError(
                result.detail ??
                  t("web.account.profile.delete.freshSignInInterrupted"),
              );
              return;
            }
            const entry: DeleteAccountResume = {
              action: "delete-account",
              key: idempotencyKey,
              viewerId,
              confirm,
              made: Date.now(),
            };
            clearHeldDeletion();
            if (saveResume(entry)) {
              window.location.assign(
                freshSignInUrl(webBase, {
                  resumeKey: idempotencyKey,
                  purpose: "delete-account",
                }),
              );
              return;
            }
            onOpen?.();
            setDeleteError(t("web.account.profile.delete.storageUnavailable"));
            return;
          }
          if (
            result.code === "unavailable" ||
            result.code === "server.internal"
          ) {
            pendingDeleteRetry.current = {
              confirm,
              key: idempotencyKey,
              resumed,
            };
            onOpen?.();
            setDeleteError(t("web.account.profile.delete.unknownOutcome"));
            return;
          }
          clearHeldDeletion();
          onOpen?.();
          setDeleteError(
            refusalText(t, result) ??
              t("web.account.profile.delete.unknownOutcome"),
          );
        })
        .catch((error: unknown) => {
          if (isRedirectError(error)) {
            clearHeldDeletion();
            const base = signOutTarget(webBase).basePath.replace(/\/+$/u, "");
            if (isAccountDeletedRedirect(error, base)) {
              window.location.replace(`${base}${routePath("account_deleted")}`);
              return;
            }
            restoreSession();
            consumeDeletedAccountOrgs(viewerId);
            throw error;
          }
          restoreSession();
          consumeDeletedAccountOrgs(viewerId);
          pendingDeleteRetry.current = {
            confirm,
            key: idempotencyKey,
            resumed,
          };
          onOpen?.();
          setDeleteError(t("web.account.profile.delete.unknownOutcome"));
        })
        .finally(() => {
          submittingRef.current = false;
          setDeleting(false);
        });
    },
    [
      clearHeldDeletion,
      leaveFrameSession,
      onOpen,
      returnPath,
      submittingRef,
      t,
      viewerId,
    ],
  );

  useEffect(() => {
    pruneResumes();
    if (!resumeParam || resumedKeyRef.current === resumeParam) return;
    resumedKeyRef.current = resumeParam;
    const entry = readResume(resumeParam, isDeletionOrEmailResume);
    if (entry && !isDeleteAccountResume(entry, resumeParam)) return;
    if (!entry) {
      stripResumeParam();
      return;
    }
    if (entry.viewerId !== viewerId) {
      dropResume(entry.key);
      stripResumeParam();
      return;
    }
    queueMicrotask(() => {
      onOpen?.();
      sendDeletion(entry.confirm, entry.key, true, webBase, initialDeletion);
    });
  }, [initialDeletion, onOpen, resumeParam, sendDeletion, viewerId, webBase]);

  const onDelete = (deletion: DeleteAccount, typed: string) => {
    const previous = pendingDeleteRetry.current;
    const sameKey = previous?.confirm === typed;
    if (!sameKey) clearHeldDeletion();
    sendDeletion(
      typed,
      sameKey ? previous.key : newIdempotencyKey(),
      sameKey ? previous.resumed : false,
      webBase,
      deletion,
    );
  };
  return { deleteError, deleting, clearHeldDeletion, setDeleteError, onDelete };
}
