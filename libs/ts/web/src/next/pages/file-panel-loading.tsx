"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { SpacePageLoading } from "@lorebay/ui/space-list";

export default function FilePanelLoading() {
  return (
    <SpacePageLoading
      page="file-view"
      release={1}
      phone={useSidePanelPhone()}
      headingLevel={2}
    />
  );
}
