import { Files } from "lucide-react";

import type { FilesWidget } from "./views/spaces/files/files-page/files-page-view";

export type WidgetId = "latest";

export const widgets = {
  latest: {
    name: "Latest results",
    icon: Files,
  },
} as const satisfies Record<WidgetId, FilesWidget>;
