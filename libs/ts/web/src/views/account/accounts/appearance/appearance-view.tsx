"use client";

import { useTranslations } from "#translator";
import { Card } from "@lorebay/ui/card";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { SettingsRow, SettingsRows } from "@lorebay/ui/settings-row";
import { SwitchRow } from "@lorebay/ui/switch";
import { SettingsTray } from "@lorebay/ui/tray";
import { useId, useSyncExternalStore, type ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import { AccountPage, type AccountPageProps } from "../account-page";
import styles from "./appearance-view.module.css";

const themeIds = ["light", "dark", "system"] as const;

const touchTargets = "(width <= 640px), (pointer: coarse)";

function subscribeTouchTargets(notify: () => void) {
  const media = window.matchMedia(touchTargets);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

export type AppearancePreferences = {
  theme: (typeof themeIds)[number];
  lessMotion: boolean;
  largerText: boolean;
  underlineLinks: boolean;
};

export type AppearanceViewProps = AccountPageProps & {
  preferences: AppearancePreferences;
  languageForm?: ReactNode;
  previews: { light: string; dark: string };
  saveState?: "saved" | "refused";
  refusalMessage?: string;
  canRetrySave?: boolean;
  onChange: (choices: AppearancePreferences) => void;
  onRetrySave: () => void;
  onUndo: () => void;
};

function PreviewImage({ src, className }: { src: string; className?: string }) {
  return <img src={src} className={className} alt="" />;
}

export function AppearanceView({
  preferences,
  previews,
  languageForm,
  saveState,
  refusalMessage,
  canRetrySave = true,
  onChange,
  onRetrySave,
  onUndo,
  ...page
}: AppearanceViewProps) {
  const t = useTranslations();
  const titleId = useId();
  const touch = useSyncExternalStore(
    subscribeTouchTargets,
    () => window.matchMedia(touchTargets).matches,
    () => false,
  );
  const themeLabels = {
    light: t("web.account.appearance.themes.light"),
    dark: t("web.account.appearance.themes.dark"),
    system: t("web.account.appearance.themes.system"),
  };
  return (
    <AccountPage {...page} screen="appearance">
      {(compact, _, guardChange) => {
        const change = guardChange((patch: Partial<AppearancePreferences>) => {
          onChange({ ...preferences, ...patch });
        });
        const selectSystem = guardChange(() => {
          if (page.frame.appearance)
            page.frame.appearance.onValueChange("system");
          else onChange(preferences);
        });
        function isCheckedSystem(target: EventTarget | null) {
          return (
            preferences.theme === "system" &&
            target instanceof Element &&
            target.closest('[data-slot="radio"][aria-checked="true"]') !== null
          );
        }
        const shortcuts = isReleased(
          "single_key_shortcuts",
          page.frame.released,
        ) && (
          <SwitchRow
            label={t("web.account.appearance.singleKeyShortcuts")}
            variant={compact ? "phone" : undefined}
            switchProps={{
              checked: page.frame.singleKeyShortcuts,
              disabled: !page.frame.onSingleKeyShortcutsChange,
              onCheckedChange: guardChange((checked) => {
                page.frame.onSingleKeyShortcutsChange?.(checked);
              }),
            }}
          />
        );
        const themeReleased = isReleased("appearance", page.frame.released);
        const themeAndReading = (
          <>
            <section className={styles.theme} aria-labelledby={titleId}>
              <h2 id={titleId}>{t("web.account.appearance.theme")}</h2>
              <RadioGroup
                aria-labelledby={titleId}
                variant="cards"
                value={preferences.theme}
                onClickCapture={(event) => {
                  if (isCheckedSystem(event.target)) selectSystem();
                }}
                onKeyDownCapture={(event) => {
                  if (
                    event.key !== " " ||
                    event.repeat ||
                    !isCheckedSystem(event.target)
                  )
                    return;
                  event.preventDefault();
                  selectSystem();
                }}
                onValueChange={(next) => {
                  if (next === "light" || next === "dark" || next === "system")
                    change({ theme: next });
                }}
              >
                <div className={styles.themes}>
                  {themeIds.map((id) => (
                    <RadioOption
                      key={id}
                      label={themeLabels[id]}
                      value={id}
                      meta={
                        <span className={styles.picture} aria-hidden="true">
                          <PreviewImage
                            src={id === "dark" ? previews.dark : previews.light}
                          />
                          {id === "system" && (
                            <PreviewImage
                              src={previews.dark}
                              className={styles.second}
                            />
                          )}
                        </span>
                      }
                    />
                  ))}
                </div>
              </RadioGroup>
            </section>
            <SettingsTray>
              <SettingsRows>
                <SettingsRow
                  label={t("web.account.appearance.motion")}
                  value=""
                  action={
                    <SegmentedControl
                      aria-label={t("web.account.appearance.motion")}
                      variant="preferences"
                      size={touch ? "touch" : undefined}
                      value={preferences.lessMotion ? "less" : "system"}
                      onValueChange={(next) => {
                        change({ lessMotion: next === "less" });
                      }}
                    >
                      <SegmentedControlItem value="system">
                        {themeLabels.system}
                      </SegmentedControlItem>
                      <SegmentedControlItem value="less">
                        {t("web.account.appearance.lessMotion")}
                      </SegmentedControlItem>
                    </SegmentedControl>
                  }
                />
                <SettingsRow
                  label={t("web.account.appearance.textSize")}
                  value=""
                  action={
                    <SegmentedControl
                      aria-label={t("web.account.appearance.textSize")}
                      variant="preferences"
                      size={touch ? "touch" : undefined}
                      value={preferences.largerText ? "larger" : "standard"}
                      onValueChange={(next) => {
                        change({ largerText: next === "larger" });
                      }}
                    >
                      <SegmentedControlItem value="standard">
                        {t("web.account.appearance.standard")}
                      </SegmentedControlItem>
                      <SegmentedControlItem value="larger">
                        <span className={styles.larger}>
                          {t("web.account.appearance.larger")}
                        </span>
                      </SegmentedControlItem>
                    </SegmentedControl>
                  }
                />
              </SettingsRows>
              <SwitchRow
                label={t("web.account.appearance.alwaysUnderlineLinks")}
                variant={compact ? "phone" : undefined}
                switchProps={{
                  checked: preferences.underlineLinks,
                  onCheckedChange: (checked) => {
                    change({ underlineLinks: checked });
                  },
                }}
              />
              {shortcuts}
              {languageForm && (
                <div className={styles.languageSlot}>{languageForm}</div>
              )}
            </SettingsTray>
          </>
        );
        return (
          <>
            {saveState === "refused" && (
              <div className={styles.feedback}>
                <Notice tone="warning" role="status">
                  {refusalMessage ?? t("web.account.appearance.saveRefused")}
                </Notice>
                {canRetrySave && (
                  <Button
                    variant="ghost"
                    size="page-action"
                    onClick={guardChange(onRetrySave)}
                  >
                    {t("web.account.appearance.tryAgain")}
                  </Button>
                )}
              </div>
            )}
            {themeReleased ? (
              themeAndReading
            ) : (
              <>
                {shortcuts && <Card size="tight">{shortcuts}</Card>}
                {languageForm && (
                  <SettingsTray>
                    <div className={styles.languageSlot}>{languageForm}</div>
                  </SettingsTray>
                )}
              </>
            )}
            {isReleased("single_key_shortcuts", page.frame.released) &&
              page.frame.singleKeyShortcutsRefused && (
                <div className={styles.feedback}>
                  <Notice tone="warning" role="status">
                    {t("web.account.appearance.singleKeyShortcutsRefused")}
                  </Notice>
                </div>
              )}
            {saveState === "saved" && (
              <div className={styles.feedback}>
                <Notice tone="success" role="status">
                  {t("web.account.appearance.saved")}
                </Notice>
                <Button
                  size="page-action"
                  variant="ghost"
                  onClick={guardChange(onUndo)}
                >
                  {t("web.account.appearance.undo")}
                </Button>
              </div>
            )}
          </>
        );
      }}
    </AccountPage>
  );
}
