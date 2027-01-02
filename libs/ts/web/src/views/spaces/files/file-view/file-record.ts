import type { Translate } from "@lorebay/ui/messages";
import { routePath, type RouteId } from "../../../../routes";
import {
  allowedRouteHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import type { GoalCheck } from "../../goals/goal-page/goal-model";
import type { FileThumbnailPreview } from "@lorebay/ui/file-thumbnail";
import type { Doc } from "@lorebay/ui/result-reader";
import type { Tested } from "../../tasks/task-page/model";
import type { CommentRoot, CommentSend } from "@lorebay/ui/comment-thread";

export interface FileTombstone {
  by: string;
  date: string;
  reason: string;
}

export function tombstoneText(t: Translate, tombstone: FileTombstone) {
  return t("web.files.tombstone.deleted", {
    by: `\u2068${tombstone.by}\u2069`,
    date: tombstone.date,
    reason: `\u2068${tombstone.reason}\u2069`,
  });
}

export type FileRecords = Readonly<Partial<Record<string, FileViewRecord>>>;

export interface FileActor {
  name: string;
  former?: boolean;
  bareName?: string;
  agent?: boolean;
  harness?: string;
  tint?: 1 | 2 | 3;
}
export interface FileCopy {
  number: number;
  basis: number;
  date: string;
  size: string;
  author: FileActor;
  scanned?: boolean;
  state?: "canceled" | "declined" | "draft" | "final" | "superseded";
  verdict?: "to review" | "delivered" | "returned" | "accepted" | "declined";
  result?: number;
  verified?: readonly Tested[];
  checkIds?: readonly string[];
  restoredFrom?: number;
  deleted?: FileTombstone;
  tombstone?: string;
  href?: string;
  source?: string;
  preview?: FileThumbnailPreview;
  picture?: {
    name: string;
    title: string;
    detail: string;
    letter?: string;
    description?: string;
  };
}
export interface FileAddress {
  record: string;
  version?: number;
  compare?: readonly [number, number];
}
export type FileAction =
  | { kind: "delete" | "restore"; version: number }
  | { kind: "remove" | "correct" | "chapter" }
  | ({ kind: "comments" } & Omit<CommentSend, "text">);

export interface FileDeletePreviewData {
  number: number;
  size: number;
  createdAt: string;
  checks: readonly {
    id: string;
    goal: string;
    check: string;
    goalTitle?: string;
    checkWording?: string;
  }[];
  results: readonly {
    taskId: string;
    task: string;
    taskTitle?: string;
    version: number;
  }[];
  pins: readonly {
    id: string;
    place: number;
    byId?: string;
    byName?: string;
    byFormer?: boolean;
  }[];
}

export type FileDeletePreviewState =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "error"; message: string }
  | {
      status: "ready";
      preview: FileDeletePreviewData;
      confirmation?: string;
      changed?: boolean;
    };

export interface FileTextComparison {
  difference: string | null;
  unavailable?: "deleted" | "too_large" | "not_text";
  largest?: string;
  sides: readonly {
    number: number;
    hiddenRuns?: number;
    download?: string;
    tombstone?: string;
  }[];
}

export function isComparableText(kind?: string) {
  return (
    kind !== undefined &&
    ["markdown", "plain_text", "csv", "json", "code", "other"].includes(kind)
  );
}

export interface FileViewRecord {
  id: string;
  href: string;
  title: string;
  filename: string;
  kind: string;
  kindCode?: string;
  detail?: string;
  role?: string;
  task?: {
    key: string;
    title: string;
    href: string;
    sponsor?: string;
    sponsorFormer?: boolean;
    reviewHref?: string;
  };
  goal?: { id?: string; title: string; href: string };
  related?: { title: string; href: string };
  live?: { title: string; href: string; question: string };
  versions: readonly FileCopy[];
  comparison?: FileTextComparison;
  text?: string;
  hiddenRuns?: number;
  textCut?: string;
  document?: Doc;
  preview?: "unsupported" | "preparing";
  description?: string;
  correctedDescription?: { text: string; by: string };
  comments?: readonly CommentRoot[];
  pins?: readonly { version: number; by: string; place: string }[];
  hiddenText?: string;
  scanReason?: string;
  checks?: readonly GoalCheck[];
  verified?: readonly Tested[];
  earlierNote?: string;
  attached?: boolean;
  attachedTo?: {
    kind: "check" | "entry" | "proposal";
    title: string;
    href?: string;
    detail?: string;
  };
  removed?: boolean;
}

export interface FilePermissions {
  review?: boolean;
  correct?: boolean;
  comment?: boolean;
  postComment?: boolean;
  remove?: boolean;
  restore?: boolean;
  delete?: boolean;
}

export const fileRoutes = ["file", "file_link", "goal_check_file"] as const;

export function filesAddress(
  scope: SceneNavigation & { webBase: string },
  route: "files" | "file",
  path?: string,
) {
  const { namespace, spaceId, spaceSlug, navigation, webBase } = scope;
  if (
    !namespace ||
    !spaceId ||
    !spaceSlug ||
    navigation.namespace !== namespace
  )
    return;
  if (route === "file" && !path) return;
  const params = { namespace, space: spaceSlug, ...(path ? { path } : {}) };
  return allowedRouteHref(
    webBase,
    navigation,
    routePath(route, params),
    route,
    { spaceId, params },
  );
}

export function fileSource(
  {
    namespace,
    navigation,
    webBase,
    spaceId,
  }: SceneNavigation & { webBase: string },
  href: string | undefined,
  routes: RouteId | readonly RouteId[] = fileRoutes,
) {
  if (!namespace || navigation.namespace !== namespace) return;
  return allowedRouteHref(webBase, navigation, href, routes, { spaceId });
}
