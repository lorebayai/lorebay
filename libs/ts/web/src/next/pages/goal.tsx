import { host } from "@host";
import { getLocale } from "next-intl/server";
import { notFound } from "next/navigation";
import { getGoalPage } from "../../api/goals";
import { getPersonRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { matchRoute, routePath } from "../../routes";
import { withinBasePath } from "../../routes/web-address";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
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

function requestLinkToken(shortLink: string | null | undefined) {
  if (!shortLink) return undefined;
  const configured = new URL(host.bases.web);
  const parsed = URL.parse(shortLink);
  if (!parsed || parsed.origin !== configured.origin) return undefined;
  const prefix = configured.pathname.replace(/\/+$/u, "");
  if (!withinBasePath(parsed.pathname, prefix)) return undefined;
  const relative = parsed.pathname.slice(prefix.length) || "/";
  const matched = matchRoute(relative);
  return matched?.id === "request_link" ? matched.params.token : undefined;
}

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
  const [stepUpRequest] = await Promise.all([
    achievement &&
    hasClaimed &&
    isReleased("step_up", page.navigation.released) &&
    isReleased("short_links", page.navigation.released)
      ? call(getPersonRequest, {
          ...ids,
          request: achievement.request.id,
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
        spaceName={space.name}
        goal={goal}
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
    "ui.goals",
    "ui.goalChecks",
    "ui.charts",
    "ui.agentWidgets",
    "web.spaces",
  ],
  GoalPage,
);
