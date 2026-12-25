import { getLocale } from "next-intl/server";
import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import { pageTitleMetadata } from "../page-metadata";

export const generateMetadata = pageTitleMetadata("web.shell.pageNames.task");

import { readTaskOutline } from "../../api/outlines";
import { readTask } from "../../api/tasks";
import { routePath } from "../../routes";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { words, type Search } from "./query-values";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";
import type { TaskParams } from "./task";
import { TaskLiveClient } from "./task-live-client";
import { CHAPTER } from "./task-live-projection";

/** A whole chapter, or null when the task has none by that number. */
async function readChapter(
  scope: { namespace: string; space: string; task: string },
  number: string,
) {
  const input = { ...scope, chapter: number, order: "newest", limit: "100" };
  try {
    const answer = await call(readTaskOutline, input);
    let cursor = answer.next_cursor;
    while (cursor !== null) {
      const page = await call(readTaskOutline, { ...input, cursor });
      answer.objects.push(...page.objects);
      cursor = page.next_cursor;
    }
    return { ...answer, next_cursor: null };
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.fieldErrors?.some(({ field }) => field === "chapter")
    )
      return null;
    throw error;
  }
}

async function readTaskLivePage(
  { namespace, space, key }: TaskParams,
  at: string | undefined,
) {
  const [page, detail, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    call(readTask, { namespace, space, task: key }),
    readFrameTimeZone(),
  ]);
  if (detail.space.id !== page.space.id) notFound();
  if (!detail.started_at) return { kind: "no-run", ...page, detail } as const;
  const scope = {
    namespace: page.namespace.slug,
    space: page.space.slug,
    task: detail.key,
  };
  const index = await call(readTaskOutline, {
    ...scope,
    order: "newest",
    limit: "20",
  });
  const number = at ?? index.header?.latest_chapter?.toString();
  const chapter =
    number && CHAPTER.test(number) ? await readChapter(scope, number) : null;
  return {
    kind: "open",
    ...page,
    detail,
    index,
    chapter,
    clock: { locale: await getLocale(), now: Date.now(), timeZone },
  } as const;
}

async function TaskLivePage({
  params,
  searchParams,
}: {
  params: Promise<TaskParams>;
  searchParams?: Promise<Search>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("task_live");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [resolved, search] = await Promise.all([params, searchParams]);
    const at = search?.at;
    return readTaskLivePage(
      resolved,
      at === undefined ? undefined : (words(at) ?? ""),
    );
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  const value = result.value;
  if (value.kind === "notice") return <LinkNoticePage />;
  const resolved = await params;
  redirectToCurrentSpace(address, "task_live", resolved, value.space);
  const route = {
    namespace: value.namespace.slug,
    space: value.space.slug,
    key: value.detail.key,
  };
  // A task that never ran has nothing to follow.
  if (value.kind === "no-run") redirect(routePath("task", route));
  if (resolved.key !== value.detail.key) {
    const query = (await searchParams)?.at;
    redirect(
      routePath("task_live", route) +
        (typeof query === "string" && CHAPTER.test(query)
          ? `?at=${query}`
          : ""),
    );
  }
  const { namespace, space, navigation, detail, index, chapter, clock } = value;
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <TaskLiveClient
        key={viewStateKey(namespace.id, space.id, detail.task_id)}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        namespaceId={namespace.id}
        reader={namespace.person_id ?? ""}
        space={{ role: space.role }}
        detail={{ ...detail, files: [] }}
        index={index}
        chapter={chapter}
        clock={clock}
      />
    </>
  );
}

export default withAreas(
  [
    "agents",
    "catchUp",
    "files",
    "goals",
    "knowledge",
    "outlines",
    "requests",
    "spaces",
    "tasks",
  ],
  TaskLivePage,
);
