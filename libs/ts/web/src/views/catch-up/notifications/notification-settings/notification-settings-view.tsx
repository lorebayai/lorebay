"use client";

import { useLocale, useTranslations } from "#translator";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import type { Capabilities } from "../../../../api/discovery";
import { emailOffered, isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import {
  currentSettingsNamespace,
  type SettingsFrameData,
} from "../../../../shell/settings-frame";
import { SettingsSheet } from "../../../../shell/settings-sheet";
import { SettingsTray } from "@lorebay/ui/tray";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Switch, SwitchThumb } from "@lorebay/ui/switch";
import { Tile } from "@lorebay/ui/tile";
import { TimeInput } from "@lorebay/ui/time-input";
import { Bell, ChevronDown, Target } from "lucide-react";
import {
  useContext,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type Ref,
  type RefObject,
} from "react";
import { EmailPreview } from "./email-preview";
import {
  digestTime,
  formatDigestHour,
  type MutedItem,
  type NotificationExample,
  type NotificationPreferences,
  type NotificationPreview,
} from "./model";
import styles from "./notification-settings-view.module.css";

type ViewState =
  | { state: "loading" }
  | { state: "unknown" | "no-access"; backHref?: string; onBack?: () => void }
  | { state: "offline"; onRetry: () => void }
  | {
      state: "ready" | "offline-cached";
      accountId: string;
      capabilities: Pick<Capabilities, "notifier_channels">;
      preferences?: NotificationPreferences;
      alwaysSent?: string;
      example?: NotificationExample;
      mutedItems: readonly MutedItem[];
      canEdit: boolean;
      saveError?: string;
      onPreferencesChange: (
        preferences: NotificationPreferences,
        preview?: NotificationPreview,
      ) => void;
      onUnmute: (id: string) => void;
      onRetry?: () => void;
      preview: NotificationPreview;
      previewOpen: boolean;
      onPreviewOpenChange: (open: boolean) => void;
      previewTriggerRef?: RefObject<HTMLButtonElement | null>;
      initialDisclosure?: "always-sent" | "muted";
    };

export type NotificationSettingsViewProps = ViewState & {
  frame: SettingsFrameData;
  compact: boolean;
  navigation?: RouteNavigation;
  webBase?: string;
};

function ToggleSetting({
  label,
  description,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  description?: string;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  const id = useId();
  const descriptionId = description ? `${id}-description` : undefined;
  return (
    <SettingsRow
      empty
      value={
        <div className={styles.option}>
          <div>
            <label htmlFor={id}>{label}</label>
            {description && <p id={descriptionId}>{description}</p>}
          </div>
          <Switch
            className={styles.switch}
            id={id}
            checked={checked}
            disabled={disabled}
            aria-describedby={descriptionId}
            onCheckedChange={onChange}
          >
            <SwitchThumb />
          </Switch>
        </div>
      }
    />
  );
}

function Fold({
  label,
  initiallyOpen,
  summaryRef,
  children,
}: {
  label: string;
  initiallyOpen: boolean;
  summaryRef?: Ref<HTMLElement>;
  children: ReactNode;
}) {
  return (
    <details className={styles.fold} open={initiallyOpen || undefined}>
      <summary ref={summaryRef}>
        {label}
        <Icon icon={ChevronDown} />
      </summary>
      {children}
    </details>
  );
}

function LoadingSettings({ compact }: { compact: boolean }) {
  const t = useTranslations();
  return (
    <div
      role="status"
      aria-label={t("web.catchUp.notificationSettings.loading")}
      aria-busy="true"
      className={styles.layout}
      data-compact={compact || undefined}
    >
      <Card className={styles.skeletonRows} aria-hidden="true">
        {Array.from({ length: 5 }, (_, row) => (
          <div key={row} className={styles.skeletonRow}>
            <Skeleton />
            <Skeleton />
          </div>
        ))}
      </Card>
      {!compact && (
        <Card className={styles.skeletonMail} aria-hidden="true">
          {Array.from({ length: 5 }, (_, line) => (
            <Skeleton key={line} />
          ))}
        </Card>
      )}
    </div>
  );
}

function Preferences({
  compact,
  mutes,
  feedHref,
  base,
  navigation,
  recipient,
  props,
}: {
  compact: boolean;
  mutes: boolean;
  feedHref?: string;
  base: string;
  navigation: RouteNavigation;
  recipient?: string;
  props: Extract<ViewState, { state: "ready" | "offline-cached" }>;
}) {
  const t = useTranslations();
  const {
    capabilities,
    preferences,
    alwaysSent: serverAlwaysSent,
    example,
    mutedItems,
    canEdit,
    saveError,
    onPreferencesChange,
    onUnmute,
    preview,
    previewOpen,
    onPreviewOpenChange,
    previewTriggerRef,
    initialDisclosure,
  } = props;
  const disabled = !canEdit || props.state === "offline-cached";
  const activePreferences = emailOffered(capabilities)
    ? preferences
    : undefined;
  const digest = activePreferences?.digest;
  const requestEmails = activePreferences?.requestEmails ?? false;
  const mode = preview;
  const email = activePreferences !== undefined;
  const alwaysSentText =
    serverAlwaysSent !== undefined
      ? serverAlwaysSent.trim()
      : t("web.catchUp.notificationSettings.defaultAlwaysSent");
  const timeId = useId();
  const timeErrorId = useId();
  const frequencyId = useId();
  const zoneId = useId();
  const [timeDraft, setTimeDraft] = useState<number | null>();
  const [timeError, setTimeError] = useState<string>();
  const [lastDigestTime, setLastDigestTime] = useState(digest?.time);
  const [lastDigestEnabled, setLastDigestEnabled] = useState(digest?.enabled);
  if (
    lastDigestTime !== digest?.time ||
    lastDigestEnabled !== digest?.enabled
  ) {
    setLastDigestTime(digest?.time);
    setLastDigestEnabled(digest?.enabled);
    setTimeDraft(undefined);
    setTimeError(undefined);
  }
  const locale = useLocale();
  const wholeHourRangeError = t(
    "web.catchUp.notificationSettings.wholeHourRangeError",
    { from: digestTime(0, locale), to: digestTime(23 * 60, locale) },
  );
  const wholeHourExampleError = t(
    "web.catchUp.notificationSettings.wholeHourExampleError",
    { example: digestTime(8 * 60, locale) },
  );
  const alwaysSent = useRef<HTMLElement>(null);
  const noEmail = useRef<HTMLParagraphElement>(null);
  const unmuteButtons = useRef(new Map<string, HTMLButtonElement>());
  const unmuteFocus = useRef<{
    id: string;
    nextId?: string;
    previousId?: string;
  }>(null);

  useLayoutEffect(() => {
    const origin = unmuteFocus.current;
    if (!origin || mutedItems.some(({ id }) => id === origin.id)) return;
    unmuteFocus.current = null;
    if (document.activeElement !== document.body) return;

    const target =
      (origin.nextId && unmuteButtons.current.get(origin.nextId)) ||
      (origin.previousId && unmuteButtons.current.get(origin.previousId)) ||
      unmuteButtons.current.get(mutedItems.at(-1)?.id ?? "");
    if (target && !target.disabled) target.focus();
    else (alwaysSent.current ?? noEmail.current)?.focus();
  }, [mutedItems]);

  function unmute(item: MutedItem, button: HTMLElement) {
    if (disabled) return;
    if (button.ownerDocument.activeElement === button) {
      const index = mutedItems.findIndex(({ id }) => id === item.id);
      unmuteFocus.current = {
        id: item.id,
        nextId: mutedItems[index + 1]?.id,
        previousId: mutedItems[index - 1]?.id,
      };
    }
    onUnmute(item.id);
  }

  function changeDigest(
    update: Partial<NotificationPreferences["digest"]>,
    showPreview = true,
  ) {
    if (disabled || !preferences || !digest) return;
    onPreferencesChange(
      { ...preferences, digest: { ...digest, ...update } },
      showPreview ? "digest" : undefined,
    );
  }

  return (
    <div
      className={styles.layout}
      data-compact={compact || undefined}
      data-without-email={!email || undefined}
    >
      <SettingsTray
        icon={Bell}
        heading={t("web.catchUp.notificationSettings.heading")}
        trayClassName={compact ? styles.flatTray : undefined}
        description={
          email ? t("web.catchUp.notificationSettings.description") : undefined
        }
        actions={
          compact &&
          activePreferences && (
            <Button
              ref={previewTriggerRef}
              size="page-action"
              variant="secondary"
              onClick={() => {
                onPreviewOpenChange(true);
              }}
            >
              {t("web.catchUp.notificationSettings.previewEmail")}
            </Button>
          )
        }
      >
        {!email && (
          <p ref={noEmail} tabIndex={-1} className={styles.noEmail}>
            {t("web.catchUp.notificationSettings.noEmail", {
              brand: t("brand"),
            })}
          </p>
        )}
        {email && saveError && (
          <div className={styles.saveNotice}>
            <Notice tone="danger" role="alert">
              {saveError}
            </Notice>
          </div>
        )}
        {activePreferences && (
          <ToggleSetting
            label={t("web.catchUp.notificationSettings.requestEmailsLabel")}
            description={t(
              "web.catchUp.notificationSettings.requestEmailsDescription",
            )}
            checked={requestEmails}
            disabled={disabled}
            onChange={(checked) => {
              if (!disabled)
                onPreferencesChange(
                  { ...activePreferences, requestEmails: checked },
                  "request",
                );
            }}
          />
        )}
        {email && digest && (
          <ToggleSetting
            label={t("web.catchUp.notificationSettings.sendDigest")}
            checked={digest.enabled}
            disabled={disabled}
            onChange={(enabled) => {
              changeDigest({ enabled });
            }}
          />
        )}
        {email && digest && digest.enabled && (
          <>
            <SettingsRow
              empty
              value={
                <div className={styles.schedule}>
                  <span id={frequencyId}>
                    {t("web.catchUp.notificationSettings.howOften")}
                  </span>
                  <Select
                    value={digest.frequency}
                    disabled={disabled}
                    onValueChange={(value) => {
                      if (value === "daily" || value === "weekly")
                        changeDigest({ frequency: value });
                    }}
                  >
                    <SelectTrigger
                      className={styles.control}
                      aria-labelledby={frequencyId}
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectList>
                        <SelectItem value="daily">
                          {t("web.catchUp.notificationSettings.daily")}
                        </SelectItem>
                        <SelectItem value="weekly">
                          {t("web.catchUp.notificationSettings.weekly")}
                        </SelectItem>
                      </SelectList>
                    </SelectContent>
                  </Select>
                </div>
              }
            />
            <SettingsRow
              empty
              value={
                <div className={styles.schedule}>
                  <div>
                    <label htmlFor={timeId}>
                      {t("web.catchUp.notificationSettings.time")}
                    </label>
                    <p id={zoneId}>{digest.timeZone}</p>
                  </div>
                  <TimeInput
                    id={timeId}
                    aria-describedby={
                      timeError ? `${zoneId} ${timeErrorId}` : zoneId
                    }
                    aria-invalid={Boolean(timeError) || undefined}
                    className={styles.control}
                    appearance="settings"
                    clock={
                      new Intl.Locale(locale).language === "en" ? "12" : "24"
                    }
                    value={timeDraft !== undefined ? timeDraft : digest.time}
                    required
                    disabled={disabled}
                    onValueChange={(value) => {
                      if (value === null) {
                        setTimeDraft(null);
                        setTimeError(wholeHourRangeError);
                        return;
                      }
                      if (!formatDigestHour(value)) {
                        setTimeDraft(value);
                        setTimeError(wholeHourExampleError);
                        return;
                      }
                      setTimeDraft(undefined);
                      setTimeError(undefined);
                      changeDigest({ time: value });
                    }}
                    onInvalidChange={(invalid) => {
                      if (invalid) {
                        setTimeError(wholeHourRangeError);
                      } else if (timeDraft === undefined) {
                        setTimeError(undefined);
                      } else {
                        setTimeError(
                          timeDraft === null
                            ? wholeHourRangeError
                            : formatDigestHour(timeDraft)
                              ? undefined
                              : wholeHourExampleError,
                        );
                      }
                    }}
                  />
                  {timeError && (
                    <p
                      id={timeErrorId}
                      role="alert"
                      className={styles.fieldError}
                    >
                      {timeError}
                    </p>
                  )}
                </div>
              }
            />
            <ToggleSetting
              label={t("web.catchUp.notificationSettings.skipQuietDays")}
              checked={digest.skipQuiet}
              disabled={disabled}
              onChange={(skipQuiet) => {
                changeDigest({ skipQuiet }, false);
              }}
            />
          </>
        )}
        {mutes && mutedItems.length > 0 && (
          <Fold
            label={t("web.catchUp.notificationSettings.mutedItems")}
            initiallyOpen={initialDisclosure === "muted"}
          >
            <ul className={styles.muteList}>
              {mutedItems.map((item) => (
                <li key={item.id}>
                  {item.kind === "agent" ? (
                    <AgentMark
                      variant="plain"
                      name={item.name}
                      harness={item.harness}
                      tone={item.tone}
                      nested
                      description={item.label}
                    />
                  ) : (
                    <div className={styles.muteGoal}>
                      <Tile icon={Target} size="sm" />
                      <div>
                        <strong>{item.name}</strong>
                        <p>{item.key}</p>
                      </div>
                    </div>
                  )}
                  <Button
                    ref={(button) => {
                      if (button) unmuteButtons.current.set(item.id, button);
                      else unmuteButtons.current.delete(item.id);
                    }}
                    size={compact ? "touch" : "lg"}
                    variant="ghost"
                    aria-label={t(
                      "web.catchUp.notificationSettings.unmuteAria",
                      { name: `\u2068${item.name}\u2069` },
                    )}
                    disabled={disabled}
                    onBlur={() => {
                      if (unmuteFocus.current?.id === item.id)
                        unmuteFocus.current = null;
                    }}
                    onClick={(event) => {
                      unmute(item, event.currentTarget);
                    }}
                  >
                    {t("web.catchUp.notificationSettings.unmute")}
                  </Button>
                </li>
              ))}
            </ul>
            {feedHref && (
              <Link
                href={feedHref}
                onClick={(event) => {
                  followRouteLink(event, feedHref, navigation.onNavigate);
                }}
              >
                {t("web.catchUp.notificationSettings.muteMore")}
              </Link>
            )}
          </Fold>
        )}
        {email && alwaysSentText && (
          <Fold
            label={t("web.catchUp.notificationSettings.alwaysSent")}
            initiallyOpen={initialDisclosure === "always-sent"}
            summaryRef={alwaysSent}
          >
            <p>{alwaysSentText}</p>
          </Fold>
        )}
      </SettingsTray>
      {!activePreferences ? null : compact ? (
        <SettingsSheet
          title={t("web.catchUp.notificationSettings.emailPreviewTitle")}
          open={previewOpen}
          onOpenChange={onPreviewOpenChange}
          finalFocus={() => previewTriggerRef?.current ?? null}
        >
          <EmailPreview
            mode={mode}
            preferences={activePreferences}
            example={example}
            recipient={recipient}
            base={base}
            navigation={navigation}
          />
        </SettingsSheet>
      ) : (
        <div className={styles.stickyPreview}>
          <EmailPreview
            mode={mode}
            preferences={activePreferences}
            example={example}
            recipient={recipient}
            caption
            base={base}
            navigation={navigation}
          />
        </div>
      )}
    </div>
  );
}

export function NotificationSettingsView(props: NotificationSettingsViewProps) {
  const t = useTranslations();
  const { frame, compact } = props;
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const namespace = currentSettingsNamespace(frame);
  const navigation: RouteNavigation = {
    ...props.navigation,
    released: frame.released,
    restrictedTo:
      frame.restrictedTo === undefined
        ? props.navigation?.restrictedTo
        : frame.restrictedTo,
    namespace: props.navigation?.namespace ?? namespace?.slug,
    permissions: props.navigation?.permissions ?? namespace?.permissions,
    spaces: props.navigation?.spaces ?? frame.spaces,
    onNavigate: props.navigation?.onNavigate ?? frame.onNavigate,
  };
  if (!routeIsVisible(navigation, "settings_notifications")) return null;
  const mutes = isReleased("mutes", navigation.released);
  const feedHref = allowedRouteHref(
    base,
    navigation,
    frame.personalLinks.feed ?? basedRouteHref(base, "feed"),
    "feed",
    { selectNamespace: true },
  );
  let content: ReactNode = null;
  switch (props.state) {
    case "loading":
      content = <LoadingSettings compact={compact} />;
      break;
    case "unknown":
    case "no-access": {
      const backHref = allowedRouteHref(
        base,
        navigation,
        props.backHref ??
          frame.personalLinks.profile ??
          basedRouteHref(base, "settings_profile"),
      );
      content = (
        <AddressStateView
          phone={compact}
          state={props.state}
          backHref={backHref}
          onNavigate={props.onBack ?? navigation.onNavigate}
        />
      );
      break;
    }
    case "offline":
      content = (
        <AddressStateView
          phone={compact}
          state={props.state}
          onRetry={props.onRetry}
          detail={t("web.catchUp.notificationSettings.offlineDetail")}
        />
      );
      break;
    case "ready":
    case "offline-cached":
      if (!emailOffered(props.capabilities) || props.preferences) {
        content = (
          <>
            {props.state === "offline-cached" ? (
              <OfflineNotice onRetry={props.onRetry} />
            ) : (
              <FrameOfflineNotice />
            )}
            <Preferences
              key={props.accountId}
              compact={compact}
              mutes={mutes}
              feedHref={feedHref}
              base={base}
              navigation={navigation}
              recipient={frame.viewer.email || frame.viewer.name}
              props={props}
            />
          </>
        );
      }
      break;
  }

  return <FrameWebBase.Provider value={base}>{content}</FrameWebBase.Provider>;
}
