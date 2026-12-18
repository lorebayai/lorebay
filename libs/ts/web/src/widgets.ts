import { LatestResults } from "@lorebay/ui/latest-results";
import { Files, type LucideIcon } from "lucide-react";

import type { Surface } from "./api/discovery";
import { listSpaceFiles } from "./api/files";
import type { FilesWidget } from "./views/spaces/files/files-page/files-page-view";

export type WidgetId = "latest";

export interface FilesWidgetDefinition extends FilesWidget {
  readonly surface: Surface;
  readonly read: typeof listSpaceFiles;
  readonly view: typeof LatestResults;
  readonly icon: LucideIcon;
  readonly seeAll: string;
}

export const widgets = {
  latest: {
    surface: "files_page",
    read: listSpaceFiles,
    view: LatestResults,
    name: "Latest results",
    icon: Files,
    seeAll: "?view=all",
  },
} as const satisfies Record<WidgetId, FilesWidgetDefinition>;
