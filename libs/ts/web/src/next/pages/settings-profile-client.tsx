"use client";

import { browserTimeZone, isTimeZone } from "@lorebay/ui/format";
import { useRouter, useSearchParams } from "next/navigation";
import { useMemo, useRef, useState, useSyncExternalStore } from "react";

import type {
  DownloadRefusal,
  ProfileAccount,
  ProfileField,
  ProfilePanel,
  ProfileSave,
} from "../../views/account/accounts/profile/model";
import { ProfileView } from "../../views/account/accounts/profile/profile-view";
import { withPageQuery } from "../../routes/web-address";
import {
  connectionMissing,
  newIdempotencyKey,
} from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { updateProfileAction } from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";

const dismissedZonePrefix = "lorebay:dismissed-time-zone-offer:";
const dismissedZoneListeners = new Set<() => void>();

function emptySubscribe() {
  return () => {};
}

function getDeviceTimeZone(): string {
  const zone = browserTimeZone();
  return isTimeZone(zone) ? zone : "";
}

function dismissedZoneKey(viewerId: string): string {
  return `${dismissedZonePrefix}${encodeURIComponent(viewerId)}`;
}

function subscribeDismissedZone(listener: () => void) {
  dismissedZoneListeners.add(listener);
  const onStorage = (event: StorageEvent) => {
    if (
      event.key === null ||
      event.key.startsWith(dismissedZonePrefix)
    ) {
      listener();
    }
  };
  window.addEventListener("storage", onStorage);
  return () => {
    dismissedZoneListeners.delete(listener);
    window.removeEventListener("storage", onStorage);
  };
}

function readDismissedZone(viewerId: string): string | null {
  try {
    return window.localStorage.getItem(dismissedZoneKey(viewerId));
  } catch {
    return null;
  }
}

function writeDismissedZone(viewerId: string, zone: string) {
  try {
    window.localStorage.setItem(dismissedZoneKey(viewerId), zone);
  } catch {
    // Ignore storage failures so dismissing still hides the offer for this view.
  }
  for (const listener of dismissedZoneListeners) listener();
}

function supportedTimeZones(
  current: string,
  device: string,
): readonly string[] {
  const zones = [current, device, "UTC"];
  try {
    for (const zone of Intl.supportedValuesOf("timeZone")) {
      zones.push(zone);
    }
  } catch {
    // Hosts without full ICU still keep the current zone, device zone and UTC.
  }
  return [...new Set(zones.filter(Boolean))];
}

function savedMessage(field: ProfileField): string {
  switch (field) {
    case "name":
      return "Name saved.";
    case "username":
      return "Username saved.";
    case "zone":
      return "Time zone saved.";
    case "email":
      return "Saved.";
  }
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
  usernameChange,
  exportHref,
}: {
  viewerId: string;
  returnPath: "/settings" | "/settings/profile";
  initialAccount: ProfileAccount;
  usernameChange: boolean;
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
  const [panel, setPanel] = useState<ProfilePanel | null>(null);
  const [save, setSave] = useState<ProfileSave>();
  const [dismissedOverride, setDismissedOverride] = useState<{
    viewerId: string;
    zone: string;
  } | null>(null);
  const pendingRetry = useRef<{ signature: string; key: string } | null>(null);
  const submittingRef = useRef(false);

  const deviceZone = useSyncExternalStore(
    emptySubscribe,
    getDeviceTimeZone,
    () => "",
  );
  const storedDismissedZone = useSyncExternalStore(
    subscribeDismissedZone,
    () => readDismissedZone(viewerId),
    () => null,
  );
  const dismissedZone =
    dismissedOverride?.viewerId === viewerId
      ? dismissedOverride.zone
      : storedDismissedZone;
  const deviceZoneOffer =
    deviceZone && deviceZone !== account.zone && deviceZone !== dismissedZone
      ? deviceZone
      : undefined;

  const editableFields = useMemo<readonly ProfileField[]>(
    () => (usernameChange ? ["name", "username", "zone"] : ["name", "zone"]),
    [usernameChange],
  );
  const timeZones = useMemo(
    () => supportedTimeZones(account.zone, deviceZone),
    [account.zone, deviceZone],
  );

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
                  setPanel(null);
                  setSave({
                    field,
                    state: "saved",
                    message: savedMessage(field),
                  });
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
            editableFields={editableFields}
            save={save}
            panel={panel}
            onPanelChange={handlePanelChange}
            timeZones={timeZones}
            deviceZoneOffer={deviceZoneOffer}
            onDismissZoneOffer={(zone) => {
              setDismissedOverride({ viewerId, zone });
              writeDismissedZone(viewerId, zone);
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
