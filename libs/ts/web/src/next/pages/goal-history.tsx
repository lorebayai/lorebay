import { host } from "@host";
import { getLocale } from "next-intl/server";
import { notFound } from "next/navigation";
import { getGoalHistory, getGoalPage } from "../../api/goals";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { redirectWithPageQuery } from "../../server/page-routes";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import type { GoalParams } from "./goal";
import { GoalHistoryClient } from "./goal-history-client";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { noteMovedSpace, readSpacePage, SpacePageFailure } from "./space-page";

export const generateMetadata = pageTitleMetadata("goal");

async function readGoalHistory(resolved: GoalParams, address: string) {
  const [page, locale, timeZone] = await Promise.all([
    readSpacePage(resolved),
    getLocale(),
    readFrameTimeZone(),
  ]);
  const { namespace, space } = page;
  const ids = { namespace: namespace.id, space: space.id };
  const goal = await call(getGoalPage, { ...ids, goal: resolved.key });
  if (goal.space.id !== space.id) notFound();
  if (resolved.space !== space.slug || resolved.key !== goal.key) {
    const target = webAddress(
      host.bases,
      routePath("goal_history", {
        namespace: namespace.slug,
        space: space.slug,
        key: goal.key,
      }),
    );
    noteMovedSpace(target, resolved.space, space);
    redirectWithPageQuery(host.bases.web, target.href, address);
  }
  const history = await call(getGoalHistory, {
    ...ids,
    goal: goal.id,
    limit: String(getConfig().lists.rows),
  });
  if (history.id !== goal.id || history.key !== goal.key) notFound();
  return { ...page, goal, history, locale, timeZone };
}

async function GoalHistoryPage({ params }: { params: Promise<GoalParams> }) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("goal_history");
    if (access.kind === "notice") return;
    return {
      ...(await readGoalHistory(await params, address)),
      accountId: access.viewer?.userId,
    };
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (!result.value) return <LinkNoticePage />;
  const {
    namespace,
    space,
    navigation,
    goal,
    history,
    locale,
    timeZone,
    accountId,
  } = result.value;
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <GoalHistoryClient
        key={viewStateKey(namespace.id, space.id, goal.id, accountId)}
        namespaceId={namespace.id}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        goal={goal}
        history={history}
        locale={locale}
        timeZone={timeZone}
      />
    </>
  );
}

export default withAreas(
  ["web.goalPages", "ui.goalCards", "ui.files", "web.spaces"],
  GoalHistoryPage,
);
