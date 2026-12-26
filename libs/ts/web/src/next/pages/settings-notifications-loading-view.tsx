"use client";

import { useContext } from "react";

import { matchRoute, pageRoute, routes } from "../../routes";
import { FrameContext } from "../../shell/frame-context";
import { NotificationSettingsView } from "../../views/catch-up/notifications/notification-settings/notification-settings-view";
import { PersonalSection } from "./personal-section";

export function NotificationSettingsLoadingView() {
  const context = useContext(FrameContext);
  const pages = context?.frame.pageRoutes ?? routes;
  const match = context ? matchRoute(context.path, pages) : null;
  const entry = match ? pageRoute(match.id, pages) : undefined;
  const title = entry?.searchName ?? "Settings";

  return (
    <PersonalSection title={title}>
      {({ compact, frame }) => (
        <NotificationSettingsView
          state="loading"
          frame={frame}
          compact={compact}
        />
      )}
    </PersonalSection>
  );
}
