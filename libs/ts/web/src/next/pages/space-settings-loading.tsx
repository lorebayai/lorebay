"use client";

import { useMedia } from "@lorebay/ui/goal-live-road";

import { settingsCompactViewport } from "../../shell/settings-frame";
import { SpaceSettingsLoading as SpaceSettingsSkeleton } from "../../views/spaces/spaces/space-settings/space-settings-loading";

export default function SpaceSettingsLoading() {
  return <SpaceSettingsSkeleton phone={useMedia(settingsCompactViewport)} />;
}
