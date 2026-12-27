"use client";

import { useTranslations } from "#translator";
import type { RouteId } from "../../../routes";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
} from "../../../shell/route-navigation";
import { AddressStateView } from "../../../shell/not-found/address-state-view";
import { CachedAccountNotice } from "../../../shell/cached-account";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { type SettingsFrameData } from "../../../shell/settings-frame";
import { Card } from "@lorebay/ui/card";
import { Skeleton } from "@lorebay/ui/skeleton";
import { useContext, type ReactNode } from "react";
import styles from "./account-page.module.css";

type AccountScreen = "sign-in-and-security" | "appearance" | "tokens";
export type GuardChange = <Args extends unknown[]>(
  change: (...args: Args) => void,
) => (...args: Args) => void;

export type AccountPageProps = {
  frame: SettingsFrameData;
  compact: boolean;
  guardChange: GuardChange;
  state?:
    "ready" | "loading" | "offline" | "offline-empty" | "unknown" | "no-access";
  onRetry: () => void;
  onBack: () => void;
};

export function useAccountDestination(
  frame: Pick<SettingsFrameData, "released" | "restrictedTo" | "namespace">,
  route: RouteId,
  href?: string,
): string | undefined {
  const base = useContext(FrameWebBase);
  return allowedRouteHref(
    base,
    {
      released: frame.released,
      restrictedTo: frame.restrictedTo,
      namespace: frame.namespace.slug,
      namespaceId: frame.namespace.id,
    },
    href ?? basedRouteHref(base, route),
    route,
  );
}

export function AccountSkeleton({
  screen,
  compact,
}: {
  screen: AccountScreen;
  compact: boolean;
}) {
  const t = useTranslations();
  const groups = {
    appearance: [3, 3],
    tokens: compact ? [1] : [3, 2],
    "sign-in-and-security": compact ? [3, 3, 1] : [3, 1, 3],
  }[screen];
  return (
    <div
      className={styles.content}
      aria-busy="true"
      aria-label={t("web.account.page.loadingPage")}
      role="status"
    >
      {groups.map((count, index) => (
        <Card
          className={styles.skeletonGroup}
          data-theme-options={
            (screen === "appearance" && index === 0) || undefined
          }
          key={index}
          aria-hidden="true"
        >
          {Array.from({ length: count }, (_, row) => (
            <div className={styles.skeletonRow} key={row}>
              <Skeleton className={styles.skeletonName} />
              <Skeleton className={styles.skeletonAction} />
            </div>
          ))}
        </Card>
      ))}
    </div>
  );
}

export function AccountPage({
  compact,
  guardChange,
  screen,
  state = "ready",
  onRetry,
  onBack,
  children,
}: AccountPageProps & {
  screen: AccountScreen;
  children: (
    compact: boolean,
    offline: boolean,
    guardChange: GuardChange,
  ) => ReactNode;
}) {
  const t = useTranslations();
  const offline = state === "offline";
  const backLabel =
    screen === "sign-in-and-security"
      ? t("web.account.page.backTo.signInAndSecurity")
      : screen === "appearance"
        ? t("web.account.page.backTo.appearance")
        : t("web.account.page.backTo.tokens");

  if (state === "unknown" || state === "no-access")
    return (
      <AddressStateView
        state={state}
        phone={compact}
        onBack={onBack}
        backLabel={backLabel}
      />
    );
  if (state === "offline-empty")
    return (
      <AddressStateView state="offline" phone={compact} onRetry={onRetry} />
    );
  if (state === "loading")
    return <AccountSkeleton screen={screen} compact={compact} />;
  return (
    <div className={styles.content}>
      {offline ? (
        <CachedAccountNotice onRetry={onRetry} />
      ) : (
        <FrameOfflineNotice />
      )}
      {children(compact, offline, guardChange)}
    </div>
  );
}
