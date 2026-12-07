"use client";

import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { SwitchRow } from "@lorebay/ui/switch";
import { SettingsTray } from "@lorebay/ui/tray";
import { Palette } from "lucide-react";
import { useId, useSyncExternalStore } from "react";
import { isReleased } from "../../../../capabilities";
import { AccountPage, type AccountPageProps } from "../account-page";
import styles from "./appearance-view.module.css";

const themes = [
  { id: "light", label: "Light" },
  { id: "dark", label: "Dark" },
  { id: "system", label: "Match my device" },
] as const;

const touchTargets = "(width <= 640px), (pointer: coarse)";

function subscribeTouchTargets(notify: () => void) {
  const media = window.matchMedia(touchTargets);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

export type AppearancePreferences = {
  theme: (typeof themes)[number]["id"];
  lessMotion: boolean;
  largerText: boolean;
  underlineLinks: boolean;
};

export type AppearanceViewProps = AccountPageProps & {
  preferences: AppearancePreferences;
  previews: { light: string; dark: string };
  saveState?: "saved" | "refused";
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
  saveState,
  onChange,
  onRetrySave,
  onUndo,
  ...page
}: AppearanceViewProps) {
  const titleId = useId();
  const touch = useSyncExternalStore(
    subscribeTouchTargets,
    () => window.matchMedia(touchTargets).matches,
    () => false,
  );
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
        return (
          <>
            {saveState === "refused" && (
              <div className={styles.feedback}>
                <Notice tone="warning" role="status">
                  Couldn’t save your appearance. Your previous choices still
                  apply.
                </Notice>
                <Button
                  variant="ghost"
                  size="page-action"
                  onClick={guardChange(onRetrySave)}
                >
                  Try again
                </Button>
              </div>
            )}
            <section className={styles.theme} aria-labelledby={titleId}>
              <h2 id={titleId}>Theme</h2>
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
                  {themes.map(({ id, label }) => (
                    <RadioOption
                      key={id}
                      label={label}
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
            <SettingsTray heading="Reading and motion" icon={Palette}>
              <SettingsRow
                label="Motion"
                value={
                  <SegmentedControl
                    aria-label="Motion"
                    variant="preferences"
                    size={touch ? "touch" : undefined}
                    value={preferences.lessMotion ? "less" : "system"}
                    onValueChange={(next) => {
                      change({ lessMotion: next === "less" });
                    }}
                  >
                    <SegmentedControlItem value="system">
                      Match my device
                    </SegmentedControlItem>
                    <SegmentedControlItem value="less">
                      Less motion
                    </SegmentedControlItem>
                  </SegmentedControl>
                }
              />
              <SettingsRow
                label="Text size"
                value={
                  <SegmentedControl
                    aria-label="Text size"
                    variant="preferences"
                    size={touch ? "touch" : undefined}
                    value={preferences.largerText ? "larger" : "standard"}
                    onValueChange={(next) => {
                      change({ largerText: next === "larger" });
                    }}
                  >
                    <SegmentedControlItem value="standard">
                      Standard
                    </SegmentedControlItem>
                    <SegmentedControlItem value="larger">
                      <span className={styles.larger}>Larger</span>
                    </SegmentedControlItem>
                  </SegmentedControl>
                }
              />
              <SwitchRow
                label="Always underline links"
                variant={compact ? "phone" : undefined}
                switchProps={{
                  checked: preferences.underlineLinks,
                  onCheckedChange: (checked) => {
                    change({ underlineLinks: checked });
                  },
                }}
              />
              {isReleased("single_key_shortcuts", page.frame.released) && (
                <SwitchRow
                  label="Single-key shortcuts"
                  variant={compact ? "phone" : undefined}
                  switchProps={{
                    checked: page.frame.singleKeyShortcuts,
                    disabled: !page.frame.onSingleKeyShortcutsChange,
                    onCheckedChange: guardChange((checked) => {
                      page.frame.onSingleKeyShortcutsChange?.(checked);
                    }),
                  }}
                />
              )}
            </SettingsTray>
            {saveState === "saved" && (
              <div className={styles.feedback}>
                <Notice tone="success" role="status">
                  Appearance saved.
                </Notice>
                <Button
                  size="page-action"
                  variant="ghost"
                  onClick={guardChange(onUndo)}
                >
                  Undo
                </Button>
              </div>
            )}
          </>
        );
      }}
    </AccountPage>
  );
}
