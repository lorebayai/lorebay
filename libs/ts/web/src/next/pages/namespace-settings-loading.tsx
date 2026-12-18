"use client";

import { useMedia } from "@lorebay/ui/goal-live-road";
import { useContext } from "react";

import { matchRoute, pageRoute, routes } from "../../routes";
import { FrameContext } from "../../shell/frame-context";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { SettingsSection } from "../../shell/settings-section";
import { RosterLoading } from "../../views/people/members/members-view";

export default function NamespaceSettingsLoading() {
  const context = useContext(FrameContext);
  const phone = useMedia(settingsCompactViewport);
  const pages = context?.frame.pageRoutes ?? routes;
  const match = context ? matchRoute(context.path, pages) : undefined;
  const route = match ? pageRoute(match.id, pages) : undefined;

  const members = match?.id === "members" || match?.id === "member";

  return (
    <SettingsSection
      title={members ? "Members" : (route?.searchName ?? "Settings")}
    >
      {members ? <RosterLoading phone={phone} /> : null}
    </SettingsSection>
  );
}
