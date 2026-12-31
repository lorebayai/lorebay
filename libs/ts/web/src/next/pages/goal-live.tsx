import { host } from "@host";
import { getLocale } from "next-intl/server";
import { notFound } from "next/navigation";
import { getGoalOutline } from "../../api/goals";
import { getPersonRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { redirectWithPageQuery } from "../../server/page-routes";
import { viewStateKey } from "../../shell/route-navigation";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import type { GoalParams } from "./goal";
import { GoalLiveClient } from "./goal-live-client";
import { achievementRequestFor } from "./goal-projection";
import { readLiveChapter } from "./live-chapter";
import { readViewChoice } from "./live-view-choice";
import LinkNoticePage from "./link-notice";
import { words, type Search } from "./query-values";
import { guardedRead } from "./read-guard";
import { requestLinkToken } from "./request-link-token";
import { noteMovedSpace, readSpacePage, SpacePageFailure } from "./space-page";
import { CHAPTER } from "./task-live-projection";

export const generateMetadata = pageTitleMetadata("goal");

async function readGoalLive(
  resolved: GoalParams,
  at: string | undefined,
  address: string,
) {
  const page = await readSpacePage(resolved);
  const ids = { namespace: page.namespace.id, space: page.space.id };
  const limit = String(getConfig().lists.rows);
  const outline = await call(getGoalOutline, {
    ...ids,
    goal: resolved.key,
    order: "newest",
    limit,
  });
  const header = outline.header;
  if (
    !header ||
    header.goal.id !== outline.id ||
    header.goal.space.id !== page.space.id
  )
    notFound();
  const goal = header.goal;
  const reader = page.namespace.person_id ?? page.space.caller_person;
  const route = {
    namespace: page.namespace.slug,
    space: page.space.slug,
    key: goal.key,
  };
  if (resolved.space !== route.space || resolved.key !== route.key) {
    const target = webAddress(host.bases, routePath("goal_live", route));
    noteMovedSpace(target, resolved.space, page.space);
    redirectWithPageQuery(host.bases.web, target.href, address);
  }

  const achievement = achievementRequestFor(goal, reader);
  const released = page.navigation.released;
  const choice = await readViewChoice(ids.namespace);
  const readChapter = (chapter: string) =>
    readLiveChapter((cursor) =>
      call(getGoalOutline, {
        ...ids,
        goal: goal.id,
        chapter,
        order: choice.twin_order,
        limit,
        cursor,
      }),
    );
  const tail = outline.chapters.at(-1);
  const partial =
    tail &&
    tail.count >
      outline.objects.filter((item) => item.chapter === tail.number).length
      ? String(tail.number)
      : undefined;
  const selected =
    at && !outline.chapters.some(({ number }) => String(number) === at)
      ? at
      : undefined;
  const [complete, focused, stepUp, locale, timeZone] = await Promise.all([
    partial ? readChapter(partial) : undefined,
    selected ? readChapter(selected) : undefined,
    achievement &&
    goal.checks.some(({ state }) => state === "claimed_pass") &&
    isReleased("step_up", released) &&
    isReleased("short_links", released)
      ? call(getPersonRequest, {
          ...ids,
          request: achievement.request.id,
        }).catch(() => undefined)
      : undefined,
    getLocale(),
    readFrameTimeZone(),
  ]);
  for (const chapter of [complete, focused]) {
    if (!chapter) continue;
    const numbers = new Set(chapter.chapters.map(({ number }) => number));
    outline.chapters = outline.chapters
      .filter(({ number }) => !numbers.has(number))
      .concat(chapter.chapters);
    outline.objects = outline.objects
      .filter((item) => !numbers.has(item.chapter))
      .concat(chapter.objects);
  }
  return {
    ...page,
    outline: { ...outline, header },
    reader,
    choice,
    stepUpToken: requestLinkToken(stepUp?.short_link),
    clock: { locale, timeZone, now: Date.now() },
    invalid:
      at !== undefined &&
      !outline.chapters.some(({ number }) => String(number) === at),
  };
}

async function GoalLivePage({
  params,
  searchParams,
}: {
  params: Promise<GoalParams>;
  searchParams?: Promise<Search>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const [access, released] = await Promise.all([
      gate("goal_live"),
      readReleasedSurfaces(),
    ]);
    if (access.kind === "notice" || !isReleased("goal_page", released)) return;
    const [resolved, search] = await Promise.all([params, searchParams]);
    const value = words(search?.at);
    const at =
      search?.at === undefined
        ? undefined
        : value && CHAPTER.test(value)
          ? value
          : "";
    return {
      accountId: access.viewer?.userId,
      at,
      ...(await readGoalLive(resolved, at, address)),
    };
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  const page = result.value;
  if (!page) return <LinkNoticePage />;
  const { namespace, space, outline } = page;
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      {page.invalid ? (
        <AddressStateView state="unknown" />
      ) : (
        <GoalLiveClient
          key={viewStateKey(namespace.id, space.id, outline.id, page.accountId)}
          scene={{
            namespace: namespace.slug,
            spaceId: space.id,
            spaceSlug: space.slug,
            navigation: page.navigation,
          }}
          namespaceId={namespace.id}
          reader={page.reader}
          space={{ role: space.role, closed: page.closed }}
          webBase={host.bases.web}
          outline={outline}
          stepUpToken={page.stepUpToken}
          clock={page.clock}
          choice={page.choice}
          at={page.at}
        />
      )}
    </>
  );
}

export default withAreas(
  [
    "ui.goalLive",
    "ui.goalChecks",
    "ui.files",
    "web.goals",
    "web.requestReview",
    "requests",
    "web.goalOutlines",
    "web.goalPages",
    "web.outlines",
  ],
  GoalLivePage,
);
