"use client";

import { browserTimeZone, isTimeZone } from "@lorebay/ui/format";
import { useRouter, useSearchParams } from "next/navigation";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import type {
  DownloadRefusal,
  EmailChange,
  ProfileAccount,
  ProfileField,
  ProfilePanel,
  ProfileSave,
} from "../../views/account/accounts/profile/model";
import { ProfileView } from "../../views/account/accounts/profile/profile-view";
import { sameTimeZone } from "../../views/account/accounts/profile/time-zones";
import { withPageQuery } from "../../routes/web-address";
import {
  connectionMissing,
  newIdempotencyKey,
} from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import {
  recordOfferedTimeZoneAction,
  updateProfileAction,
} from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";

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

function savedMessage(field: ProfileField, linksSentCount = 0): string {
  switch (field) {
    case "name":
      return "Name saved.";
    case "username":
      return "Username saved.";
    case "zone":
      return "Time zone saved.";
    case "email":
      return linksSentCount >= 2
        ? "Confirmation links sent."
        : linksSentCount === 1
          ? "Confirmation link sent."
          : "Saved.";
  }
}

function toEmailChange(
  record: {
    new_address: string;
    confirmed: string[];
    links_sent?: string[];
  } | null,
  currentEmail: string | null,
): EmailChange | undefined {
  if (!record) return undefined;
  const normalizedCurrent = currentEmail?.toLowerCase();
  const normalizedNext = record.new_address.toLowerCase();
  const confirmed = record.confirmed.map((address) => address.toLowerCase());
  return {
    address: record.new_address,
    state: "pending",
    currentConfirmed: normalizedCurrent
      ? confirmed.includes(normalizedCurrent)
      : undefined,
    newConfirmed: confirmed.includes(normalizedNext),
    ...(record.links_sent?.length ? { linksSent: record.links_sent } : {}),
  };
}

const downloadNotices = new Map<string, DownloadRefusal>([
  ["export.expired", "expired"],
  ["export.refused", "refused"],
  ["export.voided", "voided"],
]);

export function SettingsProfileClient({
  viewerId,
  returnPath,
  initialAccount,
  initialEmailChange,
  initialOfferedZone,
  usernameChange,
  emailChangeEnabled,
  confirmBoth,
  exportHref,
}: {
  viewerId: string;
  returnPath: "/settings" | "/settings/profile";
  initialAccount: ProfileAccount;
  initialEmailChange?: EmailChange;
  initialOfferedZone: string | null;
  usernameChange: boolean;
  emailChangeEnabled: boolean;
  confirmBoth?: boolean;
  exportHref?: string;
}) {
  const router = useRouter();
  const notice = useSearchParams().get("notice") ?? "";
  const downloadRefusal = downloadNotices.get(notice);
  const refresh = useAppRefresh();
  const [account, setAccount] = useState(initialAccount);
  const [prevInitial, setPrevInitial] = useState(initialAccount);
  if (prevInitial !== initialAccount) {
    setPrevInitial(initialAccount);
    setAccount(initialAccount);
  }
  const [emailChange, setEmailChange] = useState(initialEmailChange);
  const [prevInitialEmailChange, setPrevInitialEmailChange] =
    useState(initialEmailChange);
  if (prevInitialEmailChange !== initialEmailChange) {
    setPrevInitialEmailChange(initialEmailChange);
    setEmailChange((current) =>
      initialEmailChange &&
      !initialEmailChange.linksSent &&
      current?.linksSent &&
      current.address.toLowerCase() === initialEmailChange.address.toLowerCase()
        ? { ...initialEmailChange, linksSent: current.linksSent }
        : initialEmailChange,
    );
  }
  const [panel, setPanel] = useState<ProfilePanel | null>(null);
  const [save, setSave] = useState<ProfileSave>();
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
  const submittingRef = useRef(false);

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

  return (
    <PersonalSection title="Profile">
      {({ compact, offline, frame, guardChange, webBase }) => {
        const handlePanelChange = (next: ProfilePanel | null) => {
          if (offline && next !== null) {
            guardChange(() => {})();
            return;
          }
          if (next !== panel) pendingRetry.current = null;
          setPanel(next);
          if (save?.state === "error" && next !== save.field) {
            setSave(undefined);
          } else if (next !== null && save?.state === "saved") {
            setSave(undefined);
          }
        };

        const handleSaveField = guardChange(
          (field: ProfileField, value: string) => {
            if (submittingRef.current) return;
            if (!editableFields.includes(field)) return;
            if (value === account[field]) {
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
              pendingRetry.current?.signature === signature
                ? pendingRetry.current.key
                : newIdempotencyKey();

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
                  setEmailChange(
                    toEmailChange(
                      result.value.email_change,
                      result.value.email,
                    ),
                  );
                  setPanel(null);
                  setSave({
                    field,
                    state: "saved",
                    message: savedMessage(
                      field,
                      result.value.email_change?.links_sent?.length ?? 0,
                    ),
                  });
                  if (field === "zone") {
                    const answered = deviceZone || result.value.time_zone;
                    setAnsweredOverride({ viewerId, zone: answered });
                    recordOfferedZone(answered);
                  }
                  const currentUrl = new URL(window.location.href);
                  if (
                    result.value.username !== previousUsername &&
                    currentUrl.searchParams.get("namespace") ===
                      previousUsername
                  ) {
                    const target = new URL(currentUrl.href);
                    target.search = "";
                    target.searchParams.set("namespace", result.value.username);
                    const href = withPageQuery(
                      webBase,
                      target.href,
                      currentUrl.searchParams,
                    );
                    router.replace(href);
                  } else {
                    router.refresh();
                  }
                  return;
                }
                if (result.code === "unavailable") {
                  pendingRetry.current = { signature, key: idempotencyKey };
                } else {
                  pendingRetry.current = null;
                }
                setSave({
                  field,
                  state: "error",
                  message:
                    result.detail ??
                    "We couldn’t save your profile. Try again.",
                  suggestion:
                    "suggestion" in result ? result.suggestion : undefined,
                });
              })
              .catch(() => {
                pendingRetry.current = { signature, key: idempotencyKey };
                setSave({
                  field,
                  state: "error",
                  message: "We couldn’t save your profile. Try again.",
                });
              })
              .finally(() => {
                submittingRef.current = false;
              });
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
            save={save}
            panel={panel}
            onPanelChange={handlePanelChange}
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
                setSave({ field, state: "error", message: connectionMissing });
            }}
            exportHref={exportHref}
            downloadRefusal={downloadRefusal}
            onRetry={refresh}
          />
        );
      }}
    </PersonalSection>
  );
}
