import { host } from "@host";
import { getLocale } from "next-intl/server";
import { notFound } from "next/navigation";
import { getGoalHistory, getGoalPage } from "../../api/goals";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { redirectWithPageQuery } from "../../server/page-routes";
import { walkMembers } from "../../server/people-data";
import { getViewer } from "../../server/session";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import { GoalClient } from "./goal-client";
import { otherWaitingRequestFor } from "./goal-projection";
import { readGoalStepUpToken } from "./goal-step-up-token";
import LinkNoticePage from "./link-notice";
import { inboxAddress } from "./notice-namespace";
import { guardedRead } from "./read-guard";
import { authorizedRole } from "./space-members-data";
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
  const rawHistory = await call(getGoalHistory, {
    namespace: page.namespace.id,
    space: page.space.id,
    goal: goal.id,
  }).catch(() => undefined);
  const history = rawHistory?.id === goal.id ? rawHistory : undefined;
  const canEdit =
    !page.closed &&
    page.space.role !== "viewer" &&
    goal.owner.id === page.namespace.person_id &&
    goal.state === "active";
  const members = canEdit
    ? (await walkMembers(page.namespace.id, page.space.id, false))
        .filter((m) => authorizedRole(m) !== "viewer")
        .map((m) => ({ id: m.person.id, name: m.person.name }))
    : [];
  const otherWaiting = otherWaitingRequestFor(goal, page.namespace.person_id);
  const inboxNoticeHref =
    otherWaiting && isReleased("inbox", page.navigation.released)
      ? inboxAddress(page.namespace.id, otherWaiting.request.id).href
      : undefined;
  return {
    kind: "open" as const,
    ...page,
    goal,
    history,
    members,
    stepUpToken: await readGoalStepUpToken(
      goal,
      page.namespace.person_id,
      page,
    ),
    inboxNoticeHref,
    accountId: viewer?.userId,
    clock: { locale, now: Date.now(), timeZone },
    today: new Date().toISOString().slice(0, 10),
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
    history,
    members,
    stepUpToken,
    inboxNoticeHref,
    accountId,
    clock,
    today,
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
        accountId={accountId}
        space={{ role: space.role, closed }}
        spaceName={space.name}
        goal={goal}
        history={history}
        members={members}
        today={today}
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
    "web.requests",
    "web.goals",
    "web.requestReview",
    "ui.goals",
    "ui.goalChecks",
    "ui.charts",
    "ui.agentWidgets",
    "ui.files",
    "web.spaces",
    "web.taskFiles",
  ],
  GoalPage,
);
