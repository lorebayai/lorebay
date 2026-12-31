"use client";

import { useTranslations } from "#translator";
import { renderElement } from "@ui-sdk/react/primitive";
import {
  Bell,
  Bot,
  SlidersHorizontal,
  Check,
  ChevronRight,
  CircleHelp,
  Code,
  KeyRound,
  LogOut,
  Monitor,
  Moon,
  MoreHorizontal,
  Palette,
  Settings,
  ShieldCheck,
  SquareTerminal,
  Sun,
  SunMoon,
  User,
  UserRound,
  Webhook,
  type LucideIcon,
} from "lucide-react";
import {
  useId,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Card } from "../../../primitives/card";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "../../../primitives/disclosure";
import { IconButton } from "../../../primitives/icon-button";
import { Kbd } from "../../../primitives/kbd";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
  type MenuProps,
} from "../../../primitives/menu";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import sheetStyles from "../../../primitives/sheet-motion/sheet-motion.module.css";
import { cx } from "../../../styles/cx";
import { Sidebar } from "../sidebar";
import { SidebarItem } from "../sidebar-item";
import styles from "./user-menu.module.css";

const themes = { light: Sun, dark: Moon, system: Monitor };
const themeValues = Object.keys(themes) as UserMenuTheme[];

export type UserMenuTheme = keyof typeof themes;

export type UserMenuAppearance = {
  value: UserMenuTheme;
  onValueChange: (value: UserMenuTheme) => void;
};

export type UserMenuAction = {
  href?: string;
  onSelect?: () => void;
  disabled?: boolean;
};

type UserIdentity = {
  username?: string;
  name: string;
  email: string;
  initials: string;
  avatarSrc?: string;
};

const desktopActions = {
  profile: User,
  settings: Settings,
  help: CircleHelp,
  signOut: LogOut,
};

type PhoneRowName = "agents" | "notifications" | "sessions";

const developerIcons: Readonly<Record<string, LucideIcon>> = {
  tokens: KeyRound,
  webhooks: Webhook,
  "api-reference": Code,
  "plugin-commands": SquareTerminal,
};

export interface UserMenuLabels {
  profile: string;
  settings: string;
  help: string;
  /** Names the `?` key shown beside Help. */
  helpKey: string;
  signOut: string;
  theme: string;
  themes: Record<UserMenuTheme, string>;
}

export interface UserMenuMeLabels extends Record<PhoneRowName, string> {
  /** Names the row list's navigation landmark. */
  navigation: string;
  /** The group heading above the developer links. */
  developer: string;
  appearance: string;
  help: string;
  signOut: string;
  /** Short theme names for the Appearance row's summary. */
  themes: Record<UserMenuTheme, string>;
  /** Theme names in the Appearance sheet. */
  themeChoices: Record<UserMenuTheme, string>;
}

export type UserMenuProps = Omit<MenuProps, "children"> &
  UserIdentity & {
    className?: string;
    /** Include the visible initials and any rail caption for speech input. */
    label: string;
    labels: UserMenuLabels;
    placement?: "default" | "rail";
    current?: boolean;
    /** Visible short name under the rail avatar. */
    railLabel?: string;
    appearance?: UserMenuAppearance;
    actions?: Partial<Record<keyof typeof desktopActions, UserMenuAction>>;
    children?: ReactNode;
  };

type UserMenuMePropsBase = UserIdentity & {
  className?: string;
  labels: UserMenuMeLabels;
  actions?: Partial<Record<PhoneRowName | "help" | "signOut", UserMenuAction>>;
  summaries?: Partial<Record<PhoneRowName, string>>;
};

export type UserMenuMeProps = UserMenuMePropsBase &
  (
    | { appearance: UserMenuAppearance; settingsIndex?: never }
    | {
        appearance?: never;
        settingsIndex: {
          current?: string;
          profileLabel: string;
          profileHref: string;
          appearanceHref?: string;
          allSettingsLabel?: string;
          orgHeading?: string;
          orgRows?: readonly { id: string; label: string; href: string }[];
          /** The server's own settings, after Core's rows. */
          entries?: readonly { id: string; label: string; href: string }[];
          /** Developer links after the server's entries. */
          developer?: readonly {
            id: string;
            label: string;
            href: string;
            external?: boolean;
          }[];
          onNavigate: (event: MouseEvent, href: string) => void;
        };
      }
  );

function AccountAvatar({
  avatarSrc,
  initials,
  size,
  className,
}: Pick<UserIdentity, "avatarSrc" | "initials"> & {
  size?: "md" | "lg";
  className?: string;
}) {
  return (
    <Avatar size={size} className={className} aria-hidden="true">
      {avatarSrc && <AvatarImage src={avatarSrc} alt="" />}
      <AvatarFallback>{initials}</AvatarFallback>
    </Avatar>
  );
}

function AccountIdentity({
  username,
  name,
  email,
  initials,
  avatarSrc,
  phone,
  showHandle = true,
}: UserIdentity & { phone?: boolean; showHandle?: boolean }) {
  return (
    <div className={phone ? styles.phoneIdentity : styles.identity}>
      <AccountAvatar
        initials={initials}
        avatarSrc={avatarSrc}
        size={phone ? "lg" : "md"}
      />
      <div className={styles.identityText}>
        <strong className={styles.name}>{name}</strong>
        {showHandle && (
          <span className={styles.email}>
            {phone && username ? `@${username}` : email}
          </span>
        )}
      </div>
    </div>
  );
}

function DesktopAction({
  action,
  item,
  labels,
}: {
  action?: UserMenuAction;
  item: keyof typeof desktopActions;
  labels: UserMenuLabels;
}) {
  const icon = desktopActions[item];
  const label = labels[item];
  return (
    <MenuItem
      value={item}
      label={label}
      render={
        action?.href && !action.disabled ? <a href={action.href} /> : undefined
      }
      disabled={action?.disabled}
      onSelect={action?.onSelect}
    >
      <Icon icon={icon} />
      {label}
      {item === "help" && (
        <Kbd className={styles.shortcut} label={labels.helpKey}>
          ?
        </Kbd>
      )}
    </MenuItem>
  );
}

function moveAcrossThemeRow(event: KeyboardEvent<HTMLElement>, loop: boolean) {
  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
  const active = event.target;
  if (!(active instanceof HTMLElement)) return;
  const themeRow = event.currentTarget
    .getElementsByClassName(styles.themeRow ?? "")
    .item(0);
  if (!themeRow) return;
  const fromTheme = themeRow.contains(active);
  const themeChoice = themeRow.querySelector<HTMLElement>(
    '[role="menuitemradio"][aria-checked="true"]',
  );
  if (!themeChoice) return;

  // The menu's vertical order includes only the checked choice in the Theme row.
  const items = Array.from(
    event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"]',
    ),
  ).filter((item) => item === themeChoice || !themeRow.contains(item));
  const current = items.indexOf(fromTheme ? themeChoice : active);
  if (current < 0) return;
  const nextIndex = current + (event.key === "ArrowDown" ? 1 : -1);
  const next =
    items[loop ? (nextIndex + items.length) % items.length : nextIndex];
  if (!fromTheme && next !== themeChoice) return;
  event.preventDefault();
  event.stopPropagation();
  next?.focus();
}

function currentThemeActivation(
  choice: UserMenuTheme,
  value: UserMenuTheme,
  onValueChange: UserMenuAppearance["onValueChange"],
) {
  if (choice !== value) return;
  return {
    onClickCapture() {
      onValueChange(choice);
    },
    onKeyDownCapture(event: KeyboardEvent<HTMLElement>) {
      if (
        event.repeat ||
        event.nativeEvent.isComposing ||
        (event.key !== "Enter" && event.key !== " ")
      )
        return;
      // The desktop button would also activate through its native click.
      if (event.currentTarget instanceof HTMLButtonElement)
        event.preventDefault();
      onValueChange(choice);
    },
  };
}

function DesktopAppearance({
  value,
  onValueChange,
  labels,
}: UserMenuAppearance & { labels: UserMenuLabels }) {
  return (
    <div className={styles.themeRow}>
      <Icon icon={Palette} />
      <span>{labels.theme}</span>
      <SegmentedControl
        className={styles.themeControl}
        render={
          <MenuRadioGroup
            aria-label={labels.theme}
            value={value}
            render={(props) => <div {...props} aria-orientation={undefined} />}
          />
        }
        value={value}
        onValueChange={(next) => {
          if (next && Object.hasOwn(themes, next)) {
            onValueChange(next as UserMenuTheme);
          }
        }}
      >
        {themeValues.map((choice) => {
          const label = labels.themes[choice];
          return (
            <Tooltip key={choice} type="label">
              <SegmentedControlItem
                value={choice}
                className={styles.themeChoice}
                render={
                  <MenuRadioItem
                    value={choice}
                    data-theme-choice={choice}
                    {...currentThemeActivation(choice, value, onValueChange)}
                    render={<TooltipTrigger aria-label={label} />}
                  />
                }
              >
                <Icon icon={themes[choice]} />
              </SegmentedControlItem>
              <TooltipContent side="top" align="center">
                {label}
              </TooltipContent>
            </Tooltip>
          );
        })}
      </SegmentedControl>
    </div>
  );
}

export function UserMenu({
  className,
  label,
  labels,
  name,
  email,
  initials,
  avatarSrc,
  children,
  placement = "default",
  railLabel,
  actions,
  appearance,
  current,
  presentation,
  ...props
}: UserMenuProps) {
  const rail = placement === "rail";
  const themeRow = appearance && (
    <DesktopAppearance {...appearance} labels={labels} />
  );
  const content =
    children != null ? (
      <>
        {themeRow}
        {children}
      </>
    ) : rail || actions || appearance ? (
      <>
        <DesktopAction
          item="profile"
          action={actions?.profile}
          labels={labels}
        />
        <DesktopAction
          item="settings"
          action={actions?.settings}
          labels={labels}
        />
        {themeRow}
        <DesktopAction item="help" action={actions?.help} labels={labels} />
        <MenuSeparator />
        <DesktopAction
          item="signOut"
          action={actions?.signOut}
          labels={labels}
        />
      </>
    ) : null;
  return (
    <Menu
      {...props}
      presentation={presentation ?? (rail ? "popover" : undefined)}
    >
      <MenuTrigger
        className={cx(rail ? styles.railTrigger : styles.trigger, className)}
        data-current={current || undefined}
        render={<IconButton icon={User} label={label} />}
      >
        <AccountAvatar
          avatarSrc={avatarSrc}
          initials={initials}
          className={rail ? styles.railAvatar : styles.avatar}
        />
        {rail && railLabel && (
          <>
            {" "}
            <span className={styles.railLabel}>{railLabel}</span>
          </>
        )}
      </MenuTrigger>
      <MenuContent
        align="end"
        side={rail ? "right" : undefined}
        sideOffset={rail ? 6 : undefined}
        className={rail ? styles.railMenu : undefined}
        onKeyDownCapture={
          appearance
            ? (event) => {
                moveAcrossThemeRow(event, props.loop ?? true);
              }
            : undefined
        }
        aria-label={rail ? name : undefined}
      >
        {rail ? (
          <>
            <AccountIdentity
              name={name}
              email={email}
              initials={initials}
              avatarSrc={avatarSrc}
            />
            <MenuSeparator />
            {content}
          </>
        ) : (
          <MenuGroup>
            <MenuGroupLabel>
              <span className={styles.name}>{name}</span>
              <span className={styles.email}>{email}</span>
            </MenuGroupLabel>
            <MenuSeparator />
            {content}
          </MenuGroup>
        )}
      </MenuContent>
    </Menu>
  );
}

function PhoneRowContent({
  label,
  summary,
}: {
  label: string;
  summary?: string;
}) {
  return (
    <>
      <span className={styles.rowText}>
        <span>{label}</span>
        {summary && <span className={styles.summary}>{summary}</span>}
      </span>
      <Icon icon={ChevronRight} className={styles.chevron} />
    </>
  );
}

function PhoneRow({
  label,
  summary,
  action,
  signOut,
}: {
  label: string;
  summary?: string;
  action?: UserMenuAction;
  signOut?: boolean;
}) {
  const content = signOut ? (
    label
  ) : (
    <PhoneRowContent label={label} summary={summary} />
  );
  return action?.href && !action.disabled ? (
    <a className={styles.phoneRow} href={action.href} onClick={action.onSelect}>
      {content}
    </a>
  ) : (
    <button
      className={styles.phoneRow}
      type="button"
      onClick={action?.onSelect}
      disabled={action?.disabled}
    >
      {content}
    </button>
  );
}

function PhoneAppearance({
  value,
  onValueChange,
  labels,
}: UserMenuAppearance & { labels: UserMenuMeLabels }) {
  const titleId = useId();
  return (
    <Menu presentation="sheet">
      <MenuTrigger className={styles.phoneRow}>
        <PhoneRowContent
          label={labels.appearance}
          summary={labels.themes[value]}
        />
      </MenuTrigger>
      <MenuContent
        variant="view"
        className={styles.appearanceSheet}
        aria-labelledby={titleId}
        render={(menuProps) => (
          <div
            className={sheetStyles.viewportBackdrop}
            role="dialog"
            aria-modal="true"
            aria-labelledby={titleId}
            style={{ display: "contents" }}
          >
            <VisuallyHidden render={<h1 />}>{labels.appearance}</VisuallyHidden>
            <div {...menuProps} />
          </div>
        )}
      >
        <span id={titleId} className={styles.appearanceLabel}>
          {labels.appearance}
        </span>
        <MenuRadioGroup
          className={styles.appearanceChoices}
          value={value}
          onValueChange={(next) => {
            if (next && Object.hasOwn(themes, next)) {
              onValueChange(next as UserMenuTheme);
            }
          }}
        >
          {themeValues.map((choice) => {
            return (
              <MenuRadioItem
                key={choice}
                value={choice}
                closeOnSelect
                {...currentThemeActivation(choice, value, onValueChange)}
              >
                <Icon icon={themes[choice]} className={styles.sheetIcon} />
                {labels.themeChoices[choice]}
                <MenuItemIndicator className={styles.sheetIndicator}>
                  <Icon icon={Check} />
                </MenuItemIndicator>
              </MenuRadioItem>
            );
          })}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}

export function UserMenuMe({
  className,
  labels,
  appearance,
  settingsIndex,
  actions,
  summaries,
  ...identity
}: UserMenuMeProps) {
  const t = useTranslations();
  const baseSummaryId = useId();
  if (settingsIndex) {
    type IndexRow = {
      id?: string;
      label: string;
      icon: LucideIcon;
      href?: string;
      disabled?: boolean;
      summary?: string;
      waiting?: boolean;
      external?: boolean;
    };
    const agentsRow: IndexRow = {
      id: "agents",
      label: labels.agents,
      icon: Bot,
      href: actions?.agents?.href,
      disabled: actions?.agents?.disabled,
      summary: summaries?.agents,
      waiting: Boolean(summaries?.agents),
    };
    const mainRows: IndexRow[] = [
      {
        id: "profile",
        label: settingsIndex.profileLabel,
        icon: UserRound,
        href: settingsIndex.profileHref,
      },
      {
        id: "sign-in-and-security",
        label: labels.sessions,
        icon: ShieldCheck,
        href: actions?.sessions?.href,
        disabled: actions?.sessions?.disabled,
        summary: summaries?.sessions,
      },
      {
        id: "notifications",
        label: labels.notifications,
        icon: Bell,
        href: actions?.notifications?.href,
        disabled: actions?.notifications?.disabled,
        summary: summaries?.notifications,
      },
    ].filter(({ href }) => Boolean(href));
    const tokensItem = (settingsIndex.developer ?? []).find(
      ({ id, href }) => id === "tokens" && Boolean(href),
    );
    const secondaryRows: IndexRow[] = [
      ...(settingsIndex.entries ?? []).map(({ id, label, href }) => ({
        id,
        label,
        icon: SlidersHorizontal,
        href,
      })),
      ...(settingsIndex.developer ?? [])
        .filter(({ id, href }) => id !== "tokens" && Boolean(href))
        .map(({ id, label, href, external }) => ({
          id,
          label,
          icon: developerIcons[id] ?? SlidersHorizontal,
          href,
          external,
        })),
    ];
    const orgRows = (settingsIndex.orgRows ?? []).filter(({ href }) =>
      Boolean(href),
    );
    const renderIndexItem = (
      { id, label, href, summary, waiting, disabled }: IndexRow,
      index: number,
    ) => {
      if (!href) return null;
      const rowSummaryId = `${baseSummaryId}-${id ?? String(index)}`;
      return (
        <SidebarItem
          key={id ?? href}
          href={disabled ? undefined : href}
          current={id !== undefined && id === settingsIndex.current}
          render={
            summary ? (
              (props) =>
                renderElement(
                  "a",
                  { ...props, "aria-labelledby": rowSummaryId },
                  disabled ? <button type="button" /> : undefined,
                )
            ) : disabled ? (
              <button type="button" />
            ) : undefined
          }
          aria-disabled={disabled || undefined}
          className={styles.indexRow}
          trailing={
            summary ? (
              waiting ? (
                <span className={styles.waitingTrail}>
                  <span className={styles.waitingDot} aria-hidden="true" />
                  <span className={styles.waitingText}>{` ${summary}`}</span>
                  <Icon icon={ChevronRight} className={styles.chevron} />
                  <span id={rowSummaryId} hidden>
                    {label} {summary}
                  </span>
                </span>
              ) : (
                <>
                  <span className={styles.indexSummary}>{` ${summary}`}</span>
                  <Icon icon={ChevronRight} className={styles.summaryChevron} />
                  <span id={rowSummaryId} hidden>
                    {label} {summary}
                  </span>
                </>
              )
            ) : (
              <Icon icon={ChevronRight} className={styles.chevron} />
            )
          }
          onClick={(event) => {
            if (disabled) return;
            settingsIndex.onNavigate(event, href);
          }}
        >
          {label}
        </SidebarItem>
      );
    };
    const hasMenuSettings = Boolean(settingsIndex.appearanceHref || tokensItem);
    const hasMenuSession = Boolean(actions?.help || actions?.signOut);
    const hasOverflowMenu = hasMenuSettings || hasMenuSession;
    return (
      <div className={cx(styles.me, className)}>
        <div className={styles.meHeader}>
          <AccountIdentity {...identity} phone showHandle={false} />
          {hasOverflowMenu && (
            <Menu presentation="popover">
              <MenuTrigger
                render={
                  <IconButton
                    icon={MoreHorizontal}
                    label={t("ui.blocks.userMenu.helpAndSignOut")}
                  />
                }
              />
              <MenuContent align="end">
                {settingsIndex.appearanceHref && (
                  <MenuItem
                    value="appearance"
                    label={labels.appearance}
                    render={
                      <a
                        href={settingsIndex.appearanceHref}
                        onClick={(event) => {
                          if (settingsIndex.appearanceHref)
                            settingsIndex.onNavigate(
                              event,
                              settingsIndex.appearanceHref,
                            );
                        }}
                      />
                    }
                  >
                    <Icon icon={SunMoon} />
                    {labels.appearance}
                  </MenuItem>
                )}
                {tokensItem && (
                  <MenuItem
                    value="tokens"
                    label={tokensItem.label}
                    render={
                      <a
                        href={tokensItem.href}
                        onClick={(event) => {
                          settingsIndex.onNavigate(event, tokensItem.href);
                        }}
                      />
                    }
                  >
                    <Icon icon={developerIcons.tokens ?? SlidersHorizontal} />
                    {tokensItem.label}
                  </MenuItem>
                )}
                {hasMenuSettings && hasMenuSession && <MenuSeparator />}
                {actions?.help && (
                  <MenuItem
                    value="help"
                    label={labels.help}
                    disabled={actions.help.disabled}
                    onSelect={actions.help.onSelect}
                  >
                    <Icon icon={CircleHelp} />
                    {labels.help}
                  </MenuItem>
                )}
                {actions?.signOut && (
                  <MenuItem
                    value="signOut"
                    label={labels.signOut}
                    disabled={actions.signOut.disabled}
                    onSelect={actions.signOut.onSelect}
                  >
                    <Icon icon={LogOut} />
                    {labels.signOut}
                  </MenuItem>
                )}
              </MenuContent>
            </Menu>
          )}
        </div>
        {agentsRow.href && (
          <Card className={styles.phoneCard}>
            <Sidebar
              layout="full"
              appearance="settings-index"
              className={styles.settingsIndex}
              aria-label={labels.agents}
            >
              {renderIndexItem(agentsRow, 0)}
            </Sidebar>
          </Card>
        )}
        {(mainRows.length > 0 || secondaryRows.length > 0) && (
          <Card className={styles.phoneCard}>
            <Sidebar
              layout="full"
              appearance="settings-index"
              className={styles.settingsIndex}
              aria-label={labels.navigation}
            >
              {mainRows.map((row, index) => renderIndexItem(row, index + 1))}
            </Sidebar>
            {secondaryRows.length > 0 && (
              <Disclosure
                className={styles.allSettings}
                defaultOpen={secondaryRows.some(
                  ({ id }) => id === settingsIndex.current,
                )}
              >
                <DisclosureTrigger
                  variant="row"
                  className={styles.allSettingsTrigger}
                >
                  {settingsIndex.allSettingsLabel ??
                    t("ui.blocks.userMenu.allSettings")}
                </DisclosureTrigger>
                <DisclosurePanel>
                  <Sidebar
                    layout="full"
                    appearance="settings-index"
                    className={styles.settingsIndex}
                    aria-label={
                      settingsIndex.allSettingsLabel ??
                      t("ui.blocks.userMenu.allSettings")
                    }
                  >
                    {secondaryRows.map((row, index) =>
                      renderIndexItem(row, index + 10),
                    )}
                  </Sidebar>
                </DisclosurePanel>
              </Disclosure>
            )}
          </Card>
        )}
        {orgRows.length > 0 && (
          <section className={styles.orgGroup}>
            {settingsIndex.orgHeading && (
              <h2 className={styles.orgHeading}>{settingsIndex.orgHeading}</h2>
            )}
            <Card className={styles.phoneCard}>
              <Sidebar
                layout="full"
                appearance="settings-index"
                className={styles.settingsIndex}
                aria-label={settingsIndex.orgHeading ?? labels.navigation}
              >
                {orgRows.map(({ id, label, href }, index) =>
                  renderIndexItem(
                    { id, label, icon: SlidersHorizontal, href },
                    index + 50,
                  ),
                )}
              </Sidebar>
            </Card>
          </section>
        )}
      </div>
    );
  }
  return (
    <div className={cx(styles.me, className)}>
      <AccountIdentity {...identity} phone />
      <div className={styles.indexGroup}>
        <Card
          render={<nav aria-label={labels.navigation} />}
          className={styles.phoneCard}
        >
          <PhoneRow
            label={labels.agents}
            summary={summaries?.agents}
            action={actions?.agents}
          />
          <PhoneRow
            label={labels.notifications}
            summary={summaries?.notifications}
            action={actions?.notifications}
          />
          <PhoneAppearance {...appearance} labels={labels} />
          <PhoneRow
            label={labels.sessions}
            summary={summaries?.sessions}
            action={actions?.sessions}
          />
          <PhoneRow label={labels.help} action={actions?.help} />
        </Card>
      </div>
      <Card className={styles.phoneCard}>
        <PhoneRow label={labels.signOut} action={actions?.signOut} signOut />
      </Card>
    </div>
  );
}
