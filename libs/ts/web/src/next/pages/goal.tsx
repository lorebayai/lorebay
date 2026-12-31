import { host } from "@host";
import { getLocale } from "next-intl/server";
import { notFound } from "next/navigation";
import { getGoalOutline, getGoalPage } from "../../api/goals";
import { getPersonRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestLinkToken } from "./request-link-token";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { redirectWithPageQuery } from "../../server/page-routes";
import { getViewer } from "../../server/session";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import { GoalClient } from "./goal-client";
import {
  achievementRequestFor,
  otherWaitingRequestFor,
} from "./goal-projection";
import LinkNoticePage from "./link-notice";
import { inboxAddress } from "./notice-namespace";
import { guardedRead } from "./read-guard";
import { noteMovedSpace, readSpacePage, SpacePageFailure } from "./space-page";

export const generateMetadata = pageTitleMetadata("goal");
export type GoalParams = { namespace: string; space: string; key: string };

async function readGoalRoute({ namespace, space, key }: GoalParams) {
  const [page, goal, timeZone, viewer, locale] = await Promise.all([
    readSpacePage({ namespace, space }),
    call(getGoalPage, { namespace, space, goal: key }),
    readFrameTimeZone(),
    getViewer(),
    getLocale(),
  ]);
  if (goal.space.id !== page.space.id) notFound();
  const achievement = achievementRequestFor(goal, page.namespace.person_id);
  const otherWaiting = otherWaitingRequestFor(goal, page.namespace.person_id);
  const hasClaimed = goal.checks.some((c) => c.state === "claimed_pass");
  const ids = { namespace: page.namespace.id, space: page.space.id };
  const recordedWork =
    Boolean(goal.doing_now) ||
    Object.values(goal.work.counts).some((count) => count > 0);
  const [stepUpRequest, outline] = await Promise.all([
    achievement &&
    hasClaimed &&
    isReleased("step_up", page.navigation.released) &&
    isReleased("short_links", page.navigation.released)
      ? call(getPersonRequest, {
          ...ids,
          request: achievement.request.id,
        }).catch(() => undefined)
      : undefined,
    !recordedWork &&
    goal.pursuer &&
    isReleased("live_view", page.navigation.released)
      ? call(getGoalOutline, {
          ...ids,
          goal: goal.id,
          order: "newest",
          limit: String(getConfig().lists.rows),
        }).catch(() => undefined)
      : undefined,
  ]);
  const inboxNoticeHref =
    otherWaiting && isReleased("inbox", page.navigation.released)
      ? inboxAddress(page.namespace.id, otherWaiting.request.id).href
      : undefined;
  return {
    kind: "open" as const,
    ...page,
    goal,
    hasLiveWork: recordedWork || Boolean(outline?.header?.plan),
    stepUpToken: requestLinkToken(stepUpRequest?.short_link),
    inboxNoticeHref,
    accountId: viewer?.userId,
    clock: { locale, now: Date.now(), timeZone },
  };
}

async function GoalPage({ params }: { params: Promise<GoalParams> }) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("goal");
    return access.kind === "notice"
      ? ({ kind: "notice" } as const)
      : readGoalRoute(await params);
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;
  const {
    namespace,
    space,
    closed,
    navigation,
    goal,
    stepUpToken,
    hasLiveWork,
    inboxNoticeHref,
    accountId,
    clock,
  } = result.value;
  const resolved = await params;
  if (resolved.space !== space.slug || resolved.key !== goal.key) {
    const target = webAddress(
      host.bases,
      routePath("goal", {
        namespace: namespace.slug,
        space: space.slug,
        key: goal.key,
      }),
    );
    noteMovedSpace(target, resolved.space, space);
    redirectWithPageQuery(host.bases.web, target.href, address);
  }
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <GoalClient
        key={viewStateKey(namespace.id, space.id, goal.id, accountId)}
        namespaceId={namespace.id}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        reader={namespace.person_id}
        space={{ role: space.role, closed }}
        goal={goal}
        hasLiveWork={hasLiveWork}
        stepUpToken={stepUpToken}
        inboxNoticeHref={inboxNoticeHref}
        clock={clock}
      />
    </>
  );
}

export default withAreas(
  [
    "web.goalPages",
    "web.goals",
    "web.requestReview",
    "ui.goalChecks",
    "ui.charts",
    "ui.agentWidgets",
    "web.spaces",
  ],
  GoalPage,
);
