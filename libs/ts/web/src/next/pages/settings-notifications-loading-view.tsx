"use client";

import { NotificationSettingsView } from "../../views/catch-up/notifications/notification-settings/notification-settings-view";
import { PersonalSection } from "./personal-section";

export function NotificationSettingsLoadingView({ title }: { title: string }) {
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
