"use client";

import type { RouteId } from "../../../routes";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
} from "../../../shell/route-navigation";
import { AddressStateView } from "../../../shell/not-found/address-state-view";
import {
  CachedAccountContext,
  CachedAccountNotice,
} from "../../../shell/cached-account";
import {
  SettingsFrame,
  type SettingsFrameData,
} from "../../../shell/settings-frame";
import { Card } from "@lorebay/ui/card";
import { Skeleton } from "@lorebay/ui/skeleton";
import { KeyRound } from "lucide-react";
import { useContext, useRef, type ReactNode } from "react";
import styles from "./account-page.module.css";

const titles = {
  "sign-in-and-security": "Sign-in & security",
  appearance: "Appearance",
  tokens: "Tokens",
};

type AccountScreen = keyof typeof titles;
type GuardChange = <Args extends unknown[]>(
  change: (...args: Args) => void,
) => (...args: Args) => void;

export type AccountPageProps = {
  frame: SettingsFrameData;
  state?:
    "ready" | "loading" | "offline" | "offline-empty" | "unknown" | "no-access";
  onRetry: () => void;
  onBack: () => void;
};

export function useAccountDestination(
  navigation: Pick<SettingsFrameData, "released" | "restrictedTo">,
  route: RouteId,
  href?: string,
): string | undefined {
  const base = useContext(FrameWebBase);
  return allowedRouteHref(
    base,
    { released: navigation.released, restrictedTo: navigation.restrictedTo },
    href ?? basedRouteHref(base, route),
    route,
  );
}

function AccountSkeleton({
  screen,
  compact,
}: {
  screen: AccountScreen;
  compact: boolean;
}) {
  const groups = {
    appearance: [3, 3],
    tokens: compact ? [1] : [3, 2],
    "sign-in-and-security": compact ? [3, 3, 1] : [3, 1, 3],
  }[screen];
  return (
    <div
      className={styles.content}
      aria-busy="true"
      aria-label="Loading page"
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
  frame,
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
  const unavailable = state === "unknown" || state === "no-access";
  const offline = state === "offline";
  const notice = useRef<HTMLDivElement>(null);
  const { appearance } = frame;
  const guardChange: GuardChange =
    (change) =>
    (...args) => {
      if (offline) notice.current?.focus();
      else change(...args);
    };
  return (
    <CachedAccountContext value={{ offline, notice }}>
      <SettingsFrame
        {...frame}
        appearance={
          appearance && {
            ...appearance,
            onValueChange: guardChange(appearance.onValueChange),
          }
        }
        screen={screen}
        title={titles[screen]}
        unavailable={unavailable}
        hideHeading={state === "offline-empty"}
        handoff={
          screen === "tokens" && (state === "ready" || offline)
            ? {
                icon: KeyRound,
                message: "Open Tokens in Settings on a computer.",
                offline: offline ? { onRetry } : undefined,
              }
            : undefined
        }
      >
        {({ compact }) => {
          if (state === "unknown" || state === "no-access")
            return (
              <AddressStateView
                state={state}
                phone={compact}
                onBack={onBack}
                backLabel={`Back to ${titles[screen]}`}
              />
            );
          if (state === "offline-empty")
            return (
              <AddressStateView
                state="offline"
                phone={compact}
                onRetry={onRetry}
              />
            );
          if (state === "loading")
            return <AccountSkeleton screen={screen} compact={compact} />;
          return (
            <div className={styles.content}>
              {offline && <CachedAccountNotice onRetry={onRetry} />}
              {children(compact, offline, guardChange)}
            </div>
          );
        }}
      </SettingsFrame>
    </CachedAccountContext>
  );
}
