"use client";

import { useTranslations } from "#translator";
import {
  browserTimeZone,
  isTimeZone,
  useFormats,
  type Formats,
} from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import {
  isRedirectError,
  type RedirectError,
} from "next/dist/client/components/redirect-error";
import { useRouter, useSearchParams } from "next/navigation";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import {
  mergeEmailChange,
  toEmailChange,
  type DeleteAccount,
  type DeletionRefusalOrg,
  type DownloadRefusal,
  type EmailChange,
  type ProfileAccount,
  type ProfileField,
  type ProfilePanel,
  type ProfileSave,
} from "../../views/account/accounts/profile/model";
import { ProfileView } from "../../views/account/accounts/profile/profile-view";
import { sameTimeZone } from "../../views/account/accounts/profile/time-zones";
import { routePath } from "../../routes";
import { withPageQuery } from "../../routes/web-address";
import {
  connectionMissingKey,
  newIdempotencyKey,
  refusalText,
} from "../../shell/action-result";
import {
  consumeDeletedAccountOrgs,
  saveDeletedAccountOrgs,
} from "../../shell/deleted-account-notice";
import { useFrameSessionLeave } from "../../shell/frame-context";
import { useAppRefresh } from "../../shell/navigation";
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
import {
  deleteAccountAction,
  recordOfferedTimeZoneAction,
  updateProfileAction,
  type ProfileActionResult,
} from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";
import { useLocaleScope, type LocaleScope } from "./use-locale-scope";

function emptySubscribe() {
  return () => {};
}

function getDeviceTimeZone(): string {
  const zone = browserTimeZone();
  return isTimeZone(zone) ? zone : "";
}

function supportedTimeZones(): readonly string[] {
  try {
    return ["UTC", ...Intl.supportedValuesOf("timeZone")];
  } catch {
    return ["UTC"];
  }
}

function savedMessage(
  t: Translate,
  field: ProfileField,
  linksSentCount = 0,
): string {
  switch (field) {
    case "name":
      return t("web.account.profile.saved.name");
    case "username":
      return t("web.account.profile.saved.username");
    case "zone":
      return t("web.account.profile.saved.zone");
    case "email":
      return linksSentCount > 0
        ? t("web.account.profile.saved.emailLinksSent", {
            count: linksSentCount,
          })
        : t("web.account.profile.saved.email");
  }
}

type ProfileSaveState =
  | { field: ProfileField; state: "saving" }
  | { field: ProfileField; state: "saved"; linksSentCount: number }
  | ({
      field: ProfileField;
      state: "error";
      scope?: LocaleScope;
    } & Pick<
      Extract<ProfileActionResult, { ok: false }>,
      "messageKey" | "detail"
    > & {
        suggestion?: string;
        retryAt?: string;
      });

function lockedText(t: Translate, format: Formats, retryAt: string) {
  // Rounded up, so a try at the shown minute isn't refused.
  const at = Math.ceil(Date.parse(retryAt) / 60_000) * 60_000;
  // A time of day alone would name the wrong day after a wait this long.
  const retryTime =
    at - Date.now() < 86_400_000
      ? format.time(at)
      : format.dateTime(at, { dateStyle: "medium", timeStyle: "short" });
  return t("web.account.signIn.locked", { retryTime });
}

function profileSaveText(
  t: Translate,
  format: Formats,
  save?: ProfileSaveState,
): ProfileSave | undefined {
  if (!save || save.state === "saving") return save;
  if (save.state === "saved") {
    return {
      field: save.field,
      state: save.state,
      message: savedMessage(t, save.field, save.linksSentCount),
    };
  }
  return {
    field: save.field,
    state: save.state,
    message: save.retryAt
      ? lockedText(t, format, save.retryAt)
      : (refusalText(t, save) ?? t("web.account.profile.saved.failed")),
    suggestion: save.suggestion,
  };
}

const downloadNotices = new Map<string, DownloadRefusal>([
  ["export.expired", "expired"],
  ["export.refused", "refused"],
  ["export.voided", "voided"],
]);

type EmailChangeResume = ResumeEntryBase & {
  readonly action: "change-email";
  readonly viewerId: string;
  readonly email: string;
};

function isEmailChangeResume(
  raw: unknown,
  key: string,
): raw is EmailChangeResume {
  if (!raw || typeof raw !== "object") return false;
  const entry = raw as Partial<EmailChangeResume>;
  return (
    entry.action === "change-email" &&
    entry.key === key &&
    typeof entry.viewerId === "string" &&
    typeof entry.email === "string" &&
    typeof entry.made === "number"
  );
}

type DeleteAccountResume = ResumeEntryBase & {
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

function isDeleteAccountResume(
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

function isProfileResume(
  raw: unknown,
  key: string,
): raw is DeleteAccountResume | EmailChangeResume {
  return isDeleteAccountResume(raw, key) || isEmailChangeResume(raw, key);
}

export function SettingsProfileClient({
  viewerId,
  title,
  returnPath,
  initialAccount,
  initialEmailChange,
  initialOfferedZone,
  usernameChange,
  emailChangeEnabled,
  confirmBoth,
  exportHref,
  initialDeletion,
  initialDeletionRefusal,
  initialDeletionRefusalOrgs,
}: {
  viewerId: string;
  title: string;
  returnPath: "/settings" | "/settings/profile";
  initialAccount: ProfileAccount;
  initialEmailChange?: EmailChange;
  initialOfferedZone: string | null;
  usernameChange: boolean;
  emailChangeEnabled: boolean;
  confirmBoth?: boolean;
  exportHref?: string;
  initialDeletion?: DeleteAccount;
  initialDeletionRefusal?: string;
  initialDeletionRefusalOrgs?: readonly DeletionRefusalOrg[];
}) {
  const t = useTranslations();
  const format = useFormats();
  const scope = useLocaleScope();
  const router = useRouter();
  const searchParams = useSearchParams();
  const notice = searchParams.get("notice") ?? "";
  const resumeParam = searchParams.get("resume");
  const downloadRefusal = downloadNotices.get(notice);
  const refresh = useAppRefresh();
  const leaveFrameSession = useFrameSessionLeave();
  const [account, setAccount] = useState(initialAccount);
  const [prevInitial, setPrevInitial] = useState(initialAccount);
  const [emailChange, setEmailChange] = useState(initialEmailChange);
  const [prevInitialEmail, setPrevInitialEmail] = useState({
    viewerId,
    change: initialEmailChange,
  });
  const [resumedEmailDraft, setResumedEmailDraft] = useState<string>();
  if (
    prevInitial !== initialAccount ||
    prevInitialEmail.viewerId !== viewerId ||
    prevInitialEmail.change !== initialEmailChange
  ) {
    const sameViewer = prevInitialEmail.viewerId === viewerId;
    setPrevInitial(initialAccount);
    setAccount(initialAccount);
    setPrevInitialEmail({ viewerId, change: initialEmailChange });
    setEmailChange((current) =>
      sameViewer
        ? mergeEmailChange(current, initialEmailChange)
        : initialEmailChange,
    );
    if (!sameViewer) {
      setResumedEmailDraft(undefined);
    }
  }
  const [panel, setPanel] = useState<ProfilePanel | null>(null);
  const [save, setSave] = useState<ProfileSaveState>();
  if (save?.state === "error" && save.scope && save.scope !== scope) {
    const { field, messageKey, retryAt } = save;
    setSave({ field, state: "error", messageKey, retryAt });
  }
  const [answeredOverride, setAnsweredOverride] = useState<{
    viewerId: string;
    zone: string;
  } | null>(null);
  const [capturedOffered, setCapturedOffered] = useState({
    viewerId,
    zone: initialOfferedZone,
  });
  if (capturedOffered.viewerId !== viewerId) {
    setCapturedOffered({ viewerId, zone: initialOfferedZone });
  }
  const recordedOffersRef = useRef(new Set<string>());
  const pendingRetry = useRef<{ signature: string; key: string } | null>(null);
  const pendingDeleteRetry = useRef<{
    confirm: string;
    key: string;
    resumed: boolean;
  } | null>(null);
  const resumedKeyRef = useRef<string | null>(null);
  const submittingRef = useRef(false);
  const [deleteError, setDeleteError] = useState<string>();
  const [deleting, setDeleting] = useState(false);
  const basePathRef = useRef("");
  const webBaseRef = useRef("");

  const deviceZone = useSyncExternalStore(
    emptySubscribe,
    getDeviceTimeZone,
    () => "",
  );
  // Keep the initial value per viewer so recording on view leaves the offer up for this visit.
  const offeredZone =
    answeredOverride?.viewerId === viewerId
      ? answeredOverride.zone
      : capturedOffered.zone;
  const deviceZoneOffer =
    deviceZone &&
    !sameTimeZone(deviceZone, account.zone) &&
    !sameTimeZone(deviceZone, offeredZone)
      ? deviceZone
      : undefined;

  const recordOfferedZone = useCallback(
    (zone: string) => {
      const key = `${viewerId}\0${zone}`;
      if (recordedOffersRef.current.has(key)) return;
      recordedOffersRef.current.add(key);
      void networkResult(() =>
        recordOfferedTimeZoneAction({
          viewerId,
          idempotencyKey: newIdempotencyKey(),
          returnPath,
          time_zone_offered: zone,
        }),
      )
        .then((result) => {
          if (!result.ok) recordedOffersRef.current.delete(key);
        })
        .catch(() => {
          recordedOffersRef.current.delete(key);
        });
    },
    [returnPath, viewerId],
  );

  useEffect(() => {
    if (!deviceZoneOffer) return;
    recordOfferedZone(deviceZoneOffer);
  }, [deviceZoneOffer, recordOfferedZone]);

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
      // Stage the org display list before the Server Action redirects away from Profile.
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
              setPanel("delete");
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
            setPanel("delete");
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
            setPanel("delete");
            setDeleteError(t("web.account.profile.delete.unknownOutcome"));
            return;
          }
          clearHeldDeletion();
          setPanel("delete");
          setDeleteError(
            refusalText(t, result) ??
              t("web.account.profile.delete.unknownOutcome"),
          );
        })
        .catch((error: unknown) => {
          if (isRedirectError(error)) {
            clearHeldDeletion();
            const base = basePathRef.current.replace(/\/+$/u, "");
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
          setPanel("delete");
          setDeleteError(t("web.account.profile.delete.unknownOutcome"));
        })
        .finally(() => {
          submittingRef.current = false;
          setDeleting(false);
        });
    },
    [clearHeldDeletion, leaveFrameSession, returnPath, t, viewerId],
  );

  useEffect(() => {
    pruneResumes();
    if (!resumeParam || resumedKeyRef.current === resumeParam) return;
    resumedKeyRef.current = resumeParam;
    const entry = readResume(resumeParam, isProfileResume);
    if (entry?.action === "change-email") return;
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
      setPanel("delete");
      sendDeletion(
        entry.confirm,
        entry.key,
        true,
        basePathRef.current,
        initialDeletion,
      );
    });
  }, [initialDeletion, resumeParam, sendDeletion, viewerId]);

  const editableFields = useMemo<readonly ProfileField[]>(
    () => [
      "name",
      ...(usernameChange ? (["username"] as const) : []),
      ...(emailChangeEnabled ? (["email"] as const) : []),
      "zone",
    ],
    [emailChangeEnabled, usernameChange],
  );
  const timeZones = useMemo(() => supportedTimeZones(), []);

  const sendProfile = useCallback(
    (field: ProfileField, value: string, resume?: EmailChangeResume) => {
      if (submittingRef.current) return;
      if (!editableFields.includes(field)) return;
      if (!resume && value === account[field]) {
        pendingRetry.current = null;
        setPanel(null);
        setSave(undefined);
        return;
      }
      const previousUsername = account.username;
      const patch =
        field === "name"
          ? { name: value }
          : field === "username"
            ? { username: value }
            : field === "email"
              ? { email: value }
              : { time_zone: value };
      const signature = JSON.stringify(patch);
      const idempotencyKey =
        resume?.key ??
        (pendingRetry.current?.signature === signature
          ? pendingRetry.current.key
          : newIdempotencyKey());

      submittingRef.current = true;
      setSave({ field, state: "saving" });
      void networkResult(() =>
        updateProfileAction({
          viewerId,
          idempotencyKey,
          returnPath,
          ...patch,
        }),
      )
        .then((result) => {
          if (result.ok) {
            pendingRetry.current = null;
            setAccount({
              id: result.value.id,
              name: result.value.name,
              username: result.value.username,
              email: result.value.email ?? "",
              zone: result.value.time_zone,
              photo: undefined,
            });
            const nextEmailChange = toEmailChange(
              result.value.email_change,
              result.value.email,
            );
            setEmailChange((current) =>
              mergeEmailChange(current, nextEmailChange),
            );
            setPanel(null);
            setResumedEmailDraft(undefined);
            setSave({
              field,
              state: "saved",
              linksSentCount:
                result.value.email_change?.links_sent?.length ?? 0,
            });
            if (field === "zone") {
              const answered = deviceZone || result.value.time_zone;
              setAnsweredOverride({ viewerId, zone: answered });
              recordOfferedZone(answered);
            }
            const currentUrl = new URL(window.location.href);
            if (
              result.value.username !== previousUsername &&
              currentUrl.searchParams.get("namespace") === previousUsername
            ) {
              const target = new URL(currentUrl.href);
              target.search = "";
              target.searchParams.set("namespace", result.value.username);
              const href = withPageQuery(
                webBaseRef.current,
                target.href,
                currentUrl.searchParams,
              );
              router.replace(href);
            } else {
              router.refresh();
            }
            return;
          }
          if (
            field === "email" &&
            result.code === "session.fresh_sign_in_required" &&
            !resume
          ) {
            const entry: EmailChangeResume = {
              action: "change-email",
              key: idempotencyKey,
              viewerId,
              email: value,
              made: Date.now(),
            };
            if (saveResume(entry)) {
              window.location.assign(
                freshSignInUrl(webBaseRef.current, {
                  resumeKey: idempotencyKey,
                  purpose: "change-email",
                }),
              );
              return;
            }
          }
          if (result.code === "unavailable") {
            pendingRetry.current = { signature, key: idempotencyKey };
          } else {
            pendingRetry.current = null;
          }
          if (resume) {
            setResumedEmailDraft(resume.email);
            setPanel("email");
          }
          setSave({
            field,
            state: "error",
            messageKey: result.messageKey,
            detail: result.messageKey ? undefined : result.detail,
            scope,
            suggestion: "suggestion" in result ? result.suggestion : undefined,
            retryAt: "retryAt" in result ? result.retryAt : undefined,
          });
        })
        .catch(() => {
          pendingRetry.current = { signature, key: idempotencyKey };
          if (resume) {
            setResumedEmailDraft(resume.email);
            setPanel("email");
          }
          setSave({
            field,
            state: "error",
            messageKey: "web.account.profile.saved.failed",
          });
        })
        .finally(() => {
          submittingRef.current = false;
        });
    },
    [
      account,
      deviceZone,
      editableFields,
      recordOfferedZone,
      returnPath,
      router,
      scope,
      viewerId,
    ],
  );

  useEffect(() => {
    if (!resumeParam) return;
    const entry = readResume(resumeParam, isProfileResume);
    if (entry?.action !== "change-email") return;
    dropResume(entry.key);
    stripResumeParam();
    if (entry.viewerId === viewerId)
      queueMicrotask(() => {
        sendProfile("email", entry.email, entry);
      });
  }, [resumeParam, sendProfile, viewerId]);

  return (
    <PersonalSection title={title}>
      {({ compact, offline, frame, guardChange, webBase }) => {
        basePathRef.current = signOutTarget(webBase).basePath;
        webBaseRef.current = webBase;
        const handlePanelChange = (next: ProfilePanel | null) => {
          if (offline && next !== null) {
            guardChange(() => {})();
            return;
          }
          if (next !== panel) {
            pendingRetry.current = null;
            if (next !== "email") setResumedEmailDraft(undefined);
            if (panel === "delete" && next !== "delete") {
              clearHeldDeletion();
              setDeleteError(undefined);
            } else if (next !== "delete") {
              setDeleteError(undefined);
            }
          }
          setPanel(next);
          if (save?.state === "error" && next !== save.field) {
            setSave(undefined);
          } else if (next !== null && save?.state === "saved") {
            setSave(undefined);
          }
        };

        const handleSaveField = guardChange(
          (field: ProfileField, value: string) => {
            sendProfile(field, value);
          },
        );

        return (
          <ProfileView
            frame={frame}
            webBase={webBase}
            compact={compact}
            state={offline ? "offline-cached" : "ready"}
            account={account}
            emailChange={emailChange}
            confirmBoth={confirmBoth}
            editableFields={editableFields}
            save={profileSaveText(t, format, save)}
            panel={panel}
            onPanelChange={handlePanelChange}
            initialDraft={panel === "email" ? resumedEmailDraft : undefined}
            timeZones={timeZones}
            deviceZone={deviceZone || undefined}
            deviceZoneOffer={deviceZoneOffer}
            onDismissZoneOffer={(zone) => {
              setAnsweredOverride({ viewerId, zone });
              recordOfferedZone(zone);
            }}
            onSaveField={(field, value) => {
              if (!offline) handleSaveField(field, value);
              else
                setSave({
                  field,
                  state: "error",
                  messageKey: connectionMissingKey,
                });
            }}
            exportHref={exportHref}
            downloadRefusal={downloadRefusal}
            deletion={initialDeletion}
            deletionRefusal={initialDeletionRefusal}
            deletionRefusalOrgs={initialDeletionRefusalOrgs}
            deleteError={deleteError}
            deleting={deleting}
            onDelete={guardChange((deletion: DeleteAccount, typed: string) => {
              const previous = pendingDeleteRetry.current;
              const sameKey = previous?.confirm === typed;
              if (!sameKey) clearHeldDeletion();
              const idempotencyKey = sameKey
                ? previous.key
                : newIdempotencyKey();
              const resumed = sameKey ? previous.resumed : false;
              sendDeletion(typed, idempotencyKey, resumed, webBase, deletion);
            })}
            onRetry={refresh}
          />
        );
      }}
    </PersonalSection>
  );
}
