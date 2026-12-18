"use client";

import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import type { z } from "zod";

import type { Capabilities } from "../../api/discovery";
import type {
  changeNotificationSettings,
  NotificationSettings,
} from "../../api/notifications";
import { emailOffered } from "../../capabilities";
import { routePath } from "../../routes";
import { newIdempotencyKey } from "../../shell/action-result";
import {
  formatDigestHour,
  preferencesFromSettings,
  type NotificationPreferences,
  type NotificationPreview,
} from "../../views/catch-up/notifications/notification-settings/model";
import { NotificationSettingsView } from "../../views/catch-up/notifications/notification-settings/notification-settings-view";
import { changeNotificationSettingsAction } from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";

type SettingsPatch = z.input<typeof changeNotificationSettings.input>;

function buildPatch(
  previous: NotificationPreferences,
  next: NotificationPreferences,
): SettingsPatch | null {
  const patch: SettingsPatch = {};
  if (next.requestEmails !== previous.requestEmails) {
    patch.waiting_on_you = next.requestEmails ? "on" : "off";
  }

  const digestPatch: NonNullable<SettingsPatch["digest"]> = {};
  if (next.digest.enabled !== previous.digest.enabled) {
    digestPatch.frequency = next.digest.enabled ? next.digest.frequency : "off";
  } else if (next.digest.frequency !== previous.digest.frequency) {
    digestPatch.frequency = next.digest.frequency;
  }
  if (next.digest.time !== previous.digest.time) {
    const hour = formatDigestHour(next.digest.time);
    if (!hour) return null;
    digestPatch.hour = hour;
  }
  if (next.digest.skipQuiet !== previous.digest.skipQuiet) {
    digestPatch.skip_quiet_days = next.digest.skipQuiet ? "on" : "off";
  }

  if (Object.keys(digestPatch).length > 0) {
    patch.digest = digestPatch;
  }
  return Object.keys(patch).length > 0 ? patch : null;
}

export function SettingsNotificationsClient({
  viewerId,
  capabilities,
  initialSettings,
}: {
  viewerId: string;
  capabilities: Pick<Capabilities, "notifier_channels">;
  initialSettings?: NotificationSettings;
}) {
  const router = useRouter();
  const returnPath = routePath("settings_notifications");
  const hasEmail = emailOffered(capabilities) && initialSettings !== undefined;

  const initialPrefs = initialSettings
    ? preferencesFromSettings(initialSettings)
    : undefined;

  const [preferences, setPreferences] = useState(initialPrefs);
  const [confirmed, setConfirmed] = useState(initialSettings);
  const [prevInitial, setPrevInitial] = useState(initialSettings);
  const [preview, setPreview] = useState<NotificationPreview>(
    initialSettings?.waiting_on_you === "off" ? "digest" : "request",
  );
  const [previewOpen, setPreviewOpen] = useState(false);
  const [saveError, setSaveError] = useState<string>();

  const [pendingCount, setPendingCount] = useState(0);
  const pendingRef = useRef(0);
  const optimisticRef = useRef(initialPrefs);
  const confirmedRef = useRef(initialSettings);
  const queueRef = useRef<Promise<void>>(Promise.resolve());

  useEffect(() => {
    confirmedRef.current = confirmed;
    optimisticRef.current = preferences;
  }, [confirmed, preferences]);

  if (initialSettings !== prevInitial) {
    setPrevInitial(initialSettings);
    setConfirmed(initialSettings);
    if (pendingCount === 0) {
      const synced = initialSettings
        ? preferencesFromSettings(initialSettings)
        : undefined;
      setPreferences(synced);
    }
  }

  const enqueuePatch = (
    next: NotificationPreferences,
    patch: SettingsPatch,
  ) => {
    setSaveError(undefined);
    optimisticRef.current = next;
    setPreferences(next);
    pendingRef.current += 1;
    setPendingCount(pendingRef.current);

    queueRef.current = queueRef.current
      .then(async () => {
        const idempotencyKey = newIdempotencyKey();
        const result = await networkResult(
          () =>
            changeNotificationSettingsAction({
              viewerId,
              idempotencyKey,
              returnPath,
              ...patch,
            }),
          "We couldn’t save your email preferences. Try again.",
        );
        const remaining = Math.max(0, pendingRef.current - 1);
        pendingRef.current = remaining;
        setPendingCount(remaining);

        if (result.ok) {
          confirmedRef.current = result.value;
          setConfirmed(result.value);
          if (remaining === 0) {
            const synced = preferencesFromSettings(result.value);
            optimisticRef.current = synced;
            setPreferences(synced);
            router.refresh();
          }
          return;
        }

        const fallback = confirmedRef.current
          ? preferencesFromSettings(confirmedRef.current)
          : undefined;
        optimisticRef.current = fallback;
        setPreferences(fallback);
        setSaveError(
          result.detail ??
            "We couldn’t save your email preferences. Try again.",
        );
      })
      .catch(() => {
        const remaining = Math.max(0, pendingRef.current - 1);
        pendingRef.current = remaining;
        setPendingCount(remaining);
        const fallback = confirmedRef.current
          ? preferencesFromSettings(confirmedRef.current)
          : undefined;
        optimisticRef.current = fallback;
        setPreferences(fallback);
        setSaveError("We couldn’t save your email preferences. Try again.");
      });
  };

  return (
    <PersonalSection title="Notifications">
      {({ compact, offline, frame, guardChange }) => {
        const handlePreferencesChange = guardChange(
          (
            next: NotificationPreferences,
            nextPreview?: NotificationPreview,
          ) => {
            if (nextPreview) setPreview(nextPreview);
            const current = optimisticRef.current;
            if (!current) return;
            const patch = buildPatch(current, next);
            if (!patch) return;
            enqueuePatch(next, patch);
          },
        );

        return (
          <NotificationSettingsView
            state={hasEmail && offline ? "offline-cached" : "ready"}
            accountId={viewerId}
            capabilities={capabilities}
            preferences={preferences}
            alwaysSent={confirmed?.always_sent}
            mutedItems={[]}
            canEdit={hasEmail}
            saveError={saveError}
            onPreferencesChange={handlePreferencesChange}
            onUnmute={() => {}}
            onRetry={() => {
              router.refresh();
            }}
            preview={preview}
            previewOpen={previewOpen}
            onPreviewOpenChange={setPreviewOpen}
            frame={frame}
            compact={compact}
          />
        );
      }}
    </PersonalSection>
  );
}
