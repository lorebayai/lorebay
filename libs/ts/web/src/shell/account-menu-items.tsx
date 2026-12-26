"use client";

import { Icon } from "@lorebay/ui/icon";
import { Kbd } from "@lorebay/ui/kbd";
import {
  MenuItem,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
} from "@lorebay/ui/menu";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import type { UserMenuAppearance, UserMenuLabels } from "@lorebay/ui/user-menu";
import {
  CircleHelp,
  LogOut,
  Monitor,
  Moon,
  Palette,
  Settings,
  Sun,
  User,
} from "lucide-react";
import { useRef, type KeyboardEvent } from "react";
import css from "./account-menu-items.module.css";

const choices = [
  { value: "light", icon: Sun },
  { value: "dark", icon: Moon },
  { value: "system", icon: Monitor },
] as const;

type Theme = UserMenuAppearance["value"];

export function AccountMenuItems({
  labels,
  profile,
  settings,
  helpKey,
  appearance,
  onHelp,
  onSignOut,
}: {
  labels: UserMenuLabels;
  profile?: string;
  settings?: string;
  helpKey: boolean;
  appearance?: UserMenuAppearance;
  onHelp: () => void;
  onSignOut: () => void;
}) {
  const profileItem = useRef<HTMLDivElement>(null);
  const settingsItem = useRef<HTMLDivElement>(null);
  const helpItem = useRef<HTMLDivElement>(null);
  const signOutItem = useRef<HTMLDivElement>(null);
  const themeItems = {
    light: useRef<HTMLDivElement>(null),
    dark: useRef<HTMLDivElement>(null),
    system: useRef<HTMLDivElement>(null),
  };

  function movePastTheme(event: KeyboardEvent) {
    if (!appearance || (event.key !== "ArrowUp" && event.key !== "ArrowDown"))
      return;
    const previous =
      settingsItem.current ?? profileItem.current ?? signOutItem.current;
    const next = helpItem.current;
    const active = event.target;
    const up = event.key === "ArrowUp";
    const inTheme = choices.some(
      ({ value }) => themeItems[value].current === active,
    );
    const destination = inTheme
      ? up
        ? previous
        : next
      : active === (up ? next : previous)
        ? themeItems[appearance.value].current
        : undefined;
    if (!destination) return;
    event.preventDefault();
    event.stopPropagation();
    destination.focus();
  }

  function activateCurrentTheme(value: Theme) {
    if (appearance?.value !== value) return;
    return {
      onClickCapture: () => {
        appearance.onValueChange(value);
      },
      onKeyDownCapture: (event: KeyboardEvent<HTMLElement>) => {
        if (
          event.repeat ||
          event.nativeEvent.isComposing ||
          (event.key !== "Enter" && event.key !== " ")
        )
          return;
        if (event.currentTarget instanceof HTMLButtonElement)
          event.preventDefault();
        appearance.onValueChange(value);
      },
    };
  }

  return (
    <div className={css.items} onKeyDownCapture={movePastTheme}>
      {profile && (
        <MenuItem
          ref={profileItem}
          label={labels.profile}
          render={<a href={profile} />}
        >
          <Icon icon={User} />
          {labels.profile}
        </MenuItem>
      )}
      {settings && (
        <MenuItem
          ref={settingsItem}
          label={labels.settings}
          render={<a href={settings} />}
        >
          <Icon icon={Settings} />
          {labels.settings}
        </MenuItem>
      )}
      {appearance && (
        <div className={css.theme}>
          <Icon icon={Palette} />
          <span>{labels.theme}</span>
          <SegmentedControl
            className={css.themeControl}
            render={
              <MenuRadioGroup
                aria-label={labels.theme}
                value={appearance.value}
                render={(props) => (
                  <div {...props} aria-orientation={undefined} />
                )}
              />
            }
            value={appearance.value}
            onValueChange={(next) => {
              const choice = choices.find(({ value }) => value === next);
              if (choice) appearance.onValueChange(choice.value);
            }}
          >
            {choices.map(({ value, icon }) => {
              const label = labels.themes[value];
              return (
                <Tooltip key={value} type="label">
                  <SegmentedControlItem
                    value={value}
                    className={css.choice}
                    render={
                      <MenuRadioItem
                        ref={themeItems[value]}
                        value={value}
                        data-theme-choice={value}
                        {...activateCurrentTheme(value)}
                        render={<TooltipTrigger aria-label={label} />}
                      />
                    }
                  >
                    <Icon icon={icon} />
                  </SegmentedControlItem>
                  <TooltipContent side="top" align="center">
                    {label}
                  </TooltipContent>
                </Tooltip>
              );
            })}
          </SegmentedControl>
        </div>
      )}
      <MenuItem ref={helpItem} label={labels.help} onSelect={onHelp}>
        <Icon icon={CircleHelp} />
        {labels.help}
        {helpKey && (
          <Kbd className={css.helpKey} label={labels.helpKey}>
            ?
          </Kbd>
        )}
      </MenuItem>
      <MenuSeparator />
      <MenuItem ref={signOutItem} label={labels.signOut} onSelect={onSignOut}>
        <Icon icon={LogOut} />
        {labels.signOut}
      </MenuItem>
    </div>
  );
}
