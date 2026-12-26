"use client";

import { useTranslations } from "#translator";
import { useEffect, useRef, useState } from "react";
import type { z } from "zod";

import type { Capabilities } from "../../api/discovery";
import type {
  changeNotificationSettings,
  NotificationSettings,
} from "../../api/notifications";
import { emailOffered } from "../../capabilities";
import { routePath } from "../../routes";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import {
  digestTime,
  formatDigestHour,
  preferencesFromSettings,
  type NotificationPreferences,
  type NotificationPreview,
} from "../../views/catch-up/notifications/notification-settings/model";
import { NotificationSettingsView } from "../../views/catch-up/notifications/notification-settings/notification-settings-view";
import {
  changeNotificationSettingsAction,
  type NotificationSettingsActionResult,
} from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";
import { useLocaleScope, type LocaleScope } from "./use-locale-scope";

type SettingsPatch = z.input<typeof changeNotificationSettings.input>;

type QueuedPatch = {
  patch: SettingsPatch;
  signature: string;
};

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
  title,
  capabilities,
  initialSettings,
}: {
  viewerId: string;
  title: string;
  capabilities: Pick<Capabilities, "notifier_channels">;
  initialSettings?: NotificationSettings;
}) {
  const t = useTranslations();
  const scope = useLocaleScope();
  const refresh = useAppRefresh();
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
  const [saveError, setSaveError] = useState<
    Pick<
      Extract<NotificationSettingsActionResult, { ok: false }>,
      "messageKey" | "detail"
    > & {
      scope?: LocaleScope;
    }
  >();
  if (saveError?.scope && saveError.scope !== scope) {
    setSaveError({ messageKey: saveError.messageKey });
  }

  const previewTriggerRef = useRef<HTMLButtonElement>(null);
  const [pendingCount, setPendingCount] = useState(0);
  const pendingRef = useRef(0);
  const optimisticRef = useRef(initialPrefs);
  const confirmedRef = useRef(initialSettings);
  const queueRef = useRef<QueuedPatch[]>([]);
  const drainingRef = useRef(false);
  const pendingRetryRef = useRef<{ signature: string; key: string } | null>(
    null,
  );

  useEffect(() => {
    confirmedRef.current = confirmed;
    optimisticRef.current = preferences;
  }, [confirmed, preferences]);

  if (initialSettings !== prevInitial) {
    setPrevInitial(initialSettings);
    if (pendingCount === 0) {
      setConfirmed(initialSettings);
      const synced = initialSettings
        ? preferencesFromSettings(initialSettings)
        : undefined;
      setPreferences(synced);
    }
  }

  const drainQueue = async () => {
    if (drainingRef.current) return;
    drainingRef.current = true;
    let committedInBatch = false;
    try {
      while (queueRef.current.length > 0) {
        const item = queueRef.current.shift();
        if (!item) break;
        const matchedRetry =
          pendingRetryRef.current?.signature === item.signature
            ? pendingRetryRef.current.key
            : undefined;
        if (!matchedRetry) {
          pendingRetryRef.current = null;
        }
        const idempotencyKey = matchedRetry ?? newIdempotencyKey();

        let result: NotificationSettingsActionResult;
        try {
          result = await networkResult(() =>
            changeNotificationSettingsAction({
              viewerId,
              idempotencyKey,
              returnPath,
              ...item.patch,
            }),
          );
        } catch {
          result = {
            ok: false,
            code: "unavailable",
          };
        }

        if (result.ok) {
          committedInBatch = true;
          pendingRetryRef.current = null;
          confirmedRef.current = result.value;
          setConfirmed(result.value);
          setSaveError(undefined);
          pendingRef.current = queueRef.current.length;
          setPendingCount(pendingRef.current);
          if (queueRef.current.length === 0) {
            const synced = preferencesFromSettings(result.value);
            optimisticRef.current = synced;
            setPreferences(synced);
          }
          continue;
        }

        pendingRetryRef.current =
          result.code === "unavailable"
            ? { signature: item.signature, key: idempotencyKey }
            : null;
        queueRef.current = [];
        pendingRef.current = 0;
        setPendingCount(0);
        const fallback = confirmedRef.current
          ? preferencesFromSettings(confirmedRef.current)
          : undefined;
        optimisticRef.current = fallback;
        setPreferences(fallback);
        setSaveError({
          messageKey: result.messageKey,
          detail: result.detail,
          scope,
        });
        break;
      }
    } finally {
      drainingRef.current = false;
      if (committedInBatch) {
        refresh();
      }
    }
  };

  const enqueuePatch = (
    next: NotificationPreferences,
    patch: SettingsPatch,
  ) => {
    setSaveError(undefined);
    optimisticRef.current = next;
    setPreferences(next);
    queueRef.current.push({
      patch,
      signature: JSON.stringify(patch),
    });
    pendingRef.current += 1;
    setPendingCount(pendingRef.current);
    void drainQueue();
  };

  return (
    <PersonalSection title={title}>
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
            saveError={
              saveError &&
              (saveError.messageKey === "web.account.notifications.pickHour"
                ? t("web.account.notifications.pickHour", {
                    example: digestTime(8 * 60, scope.locale),
                  })
                : saveError.messageKey ===
                      "web.account.notifications.unavailable" ||
                    saveError.messageKey ===
                      "web.account.notifications.emailUnsupported"
                  ? t("web.account.unsubscribe.changeFailed", {
                      brand: t("brand"),
                    })
                  : (refusalText(t, saveError) ??
                    t("web.account.unsubscribe.changeFailed", {
                      brand: t("brand"),
                    })))
            }
            onPreferencesChange={handlePreferencesChange}
            onUnmute={() => {}}
            onRetry={refresh}
            preview={preview}
            previewOpen={previewOpen}
            onPreviewOpenChange={setPreviewOpen}
            previewTriggerRef={previewTriggerRef}
            frame={frame}
            compact={compact}
          />
        );
      }}
    </PersonalSection>
  );
}
