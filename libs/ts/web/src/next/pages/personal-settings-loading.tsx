"use client";

import { useTranslations } from "#translator";
import { useContext } from "react";

import { matchRoute, pageRoute, routes } from "../../routes";
import { FrameContext } from "../../shell/frame-context";
import { settingsFallbackTitle } from "../../shell/settings-section";
import { AccountSkeleton } from "../../views/account/accounts/account-page";
import { ProfileLoading } from "../../views/account/accounts/profile/profile-view";
import { PersonalSection } from "./personal-section";

export default function PersonalSettingsLoadingPage() {
  const t = useTranslations();
  const context = useContext(FrameContext);
  const pages = context?.frame.pageRoutes ?? routes;
  const match = context ? matchRoute(context.path, pages) : null;
  const routeId = match?.id;
  const entry = routeId ? pageRoute(routeId, pages) : undefined;
  const title = entry?.searchName ?? settingsFallbackTitle(t);

  return (
    <PersonalSection
      title={title}
      width={routeId === "settings_tokens" ? "list" : undefined}
    >
      {({ compact }) => {
        switch (routeId) {
          case "settings":
          case "settings_profile":
            return <ProfileLoading rows={compact ? 4 : 5} />;
          case "settings_security":
            return (
              <AccountSkeleton
                screen="sign-in-and-security"
                compact={compact}
              />
            );
          case "settings_tokens":
            return <AccountSkeleton screen="tokens" compact={compact} />;
          default:
            return <AccountSkeleton screen="appearance" compact={compact} />;
        }
      }}
    </PersonalSection>
  );
}
