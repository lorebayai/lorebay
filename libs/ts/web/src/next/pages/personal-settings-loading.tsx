"use client";

import { useContext } from "react";

import { matchRoute, pageRoute, routes } from "../../routes";
import { FrameContext } from "../../shell/frame-context";
import { AccountSkeleton } from "../../views/account/accounts/account-page";
import { ProfileLoading } from "../../views/account/accounts/profile/profile-view";
import { NotificationSettingsView } from "../../views/catch-up/notifications/notification-settings/notification-settings-view";
import { PersonalSection } from "./personal-section";

export default function PersonalSettingsLoadingPage() {
  const context = useContext(FrameContext);
  const pages = context?.frame.pageRoutes ?? routes;
  const match = context ? matchRoute(context.path, pages) : null;
  const routeId = match?.id;
  const entry = routeId ? pageRoute(routeId, pages) : undefined;
  const title = entry?.searchName ?? "Settings";

  return (
    <PersonalSection title={title}>
      {({ compact, frame }) => {
        switch (routeId) {
          case "settings":
          case "settings_profile":
            return <ProfileLoading rows={compact ? 3 : 4} />;
          case "settings_security":
            return (
              <AccountSkeleton
                screen="sign-in-and-security"
                compact={compact}
              />
            );
          case "settings_notifications":
            return (
              <NotificationSettingsView
                state="loading"
                frame={frame}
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
