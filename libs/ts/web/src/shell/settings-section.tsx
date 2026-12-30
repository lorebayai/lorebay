"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { createContext, useContext, type ReactNode } from "react";

export function settingsFallbackTitle(t: Translate): string {
  return t("web.shell.pageNames.settings");
}
import { isRouteId, matchRoute, routes, type RouteId } from "../routes";
import { currentSettingsItem } from "../routes/settings";
import type { NavEntry } from "../slots";
import { FrameWebBase } from "./app-frame";
import { FrameContext, SettingsHeading } from "./frame-context";
import { FrameOfflineNotice } from "./frame-offline-notice";
import { AddressStateView } from "./not-found/address-state-view";
import { ErrorState } from "@lorebay/ui/error-state";
import styles from "./settings-frame.module.css";
import { Button } from "@lorebay/ui/button";
import {
  SettingsFrame,
  type SettingsFrameData,
  type SettingsFrameProps,
} from "./settings-frame";

export type SettingsLayoutData = {
  scope: "person" | "namespace";
  settingsNamespace?: SettingsFrameData["settingsNamespace"];
  settingsNavItems: readonly NavEntry[];
};
const SettingsLayoutContext = createContext<SettingsLayoutData | undefined>(
  undefined,
);
export function SettingsLayoutProvider({
  data,
  children,
}: {
  data: SettingsLayoutData;
  children: ReactNode;
}) {
  return <SettingsLayoutContext value={data}>{children}</SettingsLayoutContext>;
}

export type SettingsSectionProps = Pick<
  SettingsFrameProps,
  | "title"
  | "width"
  | "count"
  | "description"
  | "hideHeading"
  | "unavailable"
  | "headerAction"
  | "initialIndex"
  | "children"
> & {
  frameOverrides?: Partial<
    Pick<
      SettingsFrameData,
      "viewer" | "appearance" | "phoneNotificationsSummary"
    >
  >;
};
const screens: Partial<Record<RouteId, SettingsFrameProps["screen"]>> = {
  settings: "profile",
  settings_profile: "profile",
  settings_security: "sign-in-and-security",
  settings_notifications: "notifications",
  settings_appearance: "appearance",
  settings_tokens: "tokens",
  settings_webhooks: "webhooks",
  settings_export: "profile",
  members: "members",
  member: "members",
  audit_log: "audit-log",
  agent_registry: "agents",
};

/** Supplies a page's presentation to its shared Settings layout; render callbacks stay in client adapters. */
export function SettingsSection({
  frameOverrides,
  ...props
}: SettingsSectionProps) {
  const context = useContext(FrameContext);
  const base = useContext(FrameWebBase);
  const data = useContext(SettingsLayoutContext);
  if (!context || !data)
    throw new Error(
      "SettingsSection requires the shared app and Settings layouts",
    );
  const { frame, path } = context;
  const pages = frame.pageRoutes ?? routes;
  const entry = currentSettingsItem(base, path, data.settingsNavItems, pages);
  const match = matchRoute(path, pages);
  const title = entry?.label ?? props.title;
  return (
    <SettingsHeading value={title}>
      <SettingsFrame
        {...frame}
        {...frameOverrides}
        {...props}
        personalLinks={frame.accountLinks?.personal ?? {}}
        settingsNamespace={data.settingsNamespace}
        settingsNavItems={data.settingsNavItems}
        composition={data.scope === "namespace" ? "organization" : "shell"}
        screen={
          entry
            ? `host:${entry.id}`
            : match && isRouteId(match.id)
              ? screens[match.id]
              : undefined
        }
        title={title}
      />
    </SettingsHeading>
  );
}

export function SettingsUnavailable({
  children,
}: {
  children: SettingsFrameProps["children"];
}) {
  const t = useTranslations();
  const context = useContext(FrameContext);
  if (!context?.scope)
    return typeof children === "function"
      ? children({ compact: false })
      : children;
  const { frame, scope } = context;
  return (
    <SettingsFrame
      {...frame}
      personalLinks={frame.accountLinks?.personal ?? {}}
      composition={scope === "namespace" ? "organization" : "shell"}
      title={t("web.shell.pageNames.settings")}
      unavailable
    >
      {children}
    </SettingsFrame>
  );
}

export function SettingsReadFailure({
  detail,
  retryHref,
  sectionTitle,
}: {
  detail?: string;
  retryHref: string;
  sectionTitle?: string;
}) {
  const t = useTranslations();
  if (sectionTitle)
    return (
      <SettingsSection title={sectionTitle}>
        <FrameOfflineNotice />
        <ErrorState
          className={styles.sectionFailure}
          variant="error"
          headingLevel={2}
          appearance="shell"
          title={t("web.shell.settingsSection.failedTitle", {
            section: sectionTitle,
          })}
          detail={t("web.shell.settingsSection.failedDetail", {
            section: sectionTitle,
          })}
          action={
            <Button variant="primary" render={<a href={retryHref} />}>
              {t("web.shell.settingsSection.tryAgain")}
            </Button>
          }
        />
      </SettingsSection>
    );
  return (
    <SettingsUnavailable>
      {({ compact }) => (
        <AddressStateView
          state="error"
          phone={compact}
          detail={detail}
          retryHref={retryHref}
        />
      )}
    </SettingsUnavailable>
  );
}
