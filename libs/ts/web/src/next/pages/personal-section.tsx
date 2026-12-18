"use client";

import { useContext, useEffect, useRef, useState, type ReactNode } from "react";

import { FrameWebBase } from "../../shell/app-frame";
import { CachedAccountContext } from "../../shell/cached-account";
import { FrameContext } from "../../shell/frame-context";
import { useAppNavigate } from "../../shell/navigation";
import { type SettingsFrameData } from "../../shell/settings-frame";
import {
  SettingsSection,
  type SettingsSectionProps,
} from "../../shell/settings-section";
import type { GuardChange } from "../../views/account/accounts/account-page";

export type PersonalSectionLayout = {
  compact: boolean;
  offline: boolean;
  frame: SettingsFrameData;
  guardChange: GuardChange;
  webBase: string;
};

export function PersonalSection({
  children,
  ...sectionProps
}: Omit<SettingsSectionProps, "children"> & {
  children: (layout: PersonalSectionLayout) => ReactNode;
}) {
  const context = useContext(FrameContext);
  const webBase = useContext(FrameWebBase);
  const inherited = useContext(CachedAccountContext);
  const onNavigate = useAppNavigate();
  const notice = useRef<HTMLDivElement>(null);
  // Loopback and isolated browser environments can report `navigator.onLine === false`
  // even when this page just streamed from the server; track live connectivity transitions instead.
  const [wentOffline, setWentOffline] = useState(false);
  useEffect(() => {
    const onOffline = () => {
      setWentOffline(true);
    };
    const onOnline = () => {
      setWentOffline(false);
    };
    window.addEventListener("offline", onOffline);
    window.addEventListener("online", onOnline);
    return () => {
      window.removeEventListener("offline", onOffline);
      window.removeEventListener("online", onOnline);
    };
  }, []);

  if (!context) {
    throw new Error(
      "PersonalSection requires the shared app and Settings layouts",
    );
  }
  const offline = (inherited?.offline ?? false) || wentOffline;
  const frame: SettingsFrameData = {
    ...context.frame,
    personalLinks: context.frame.accountLinks?.personal ?? {},
    onNavigate,
  };
  const guardChange: GuardChange =
    (change) =>
    (...args) => {
      if (offline) {
        (inherited?.notice ?? notice).current?.focus();
      } else {
        change(...args);
      }
    };

  return (
    <CachedAccountContext value={inherited ?? { offline, notice }}>
      <SettingsSection {...sectionProps}>
        {({ compact }) =>
          children({ compact, offline, frame, guardChange, webBase })
        }
      </SettingsSection>
    </CachedAccountContext>
  );
}
