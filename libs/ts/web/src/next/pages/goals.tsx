import { host } from "@host";
import { formats } from "@lorebay/ui/format";
import { getLocale } from "next-intl/server";
import { listGoalsPage } from "../../api/goals";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { walkMembers } from "../../server/people-data";
import { authorizedRole } from "./space-members-data";
import { viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import { GoalsClient } from "./goals-client";
import { goalsQuery, projectGoalSummary, walkGoalsPage } from "./goals-data";
import LinkNoticePage from "./link-notice";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";
import { canActInSpace } from "./task-projection";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

export const generateMetadata = pageTitleMetadata("goals");

type Params = { namespace: string; space: string };

async function readGoalsRoute(scope: Params, search: Search) {
  const query = goalsQuery(search);
  const page = await readSpacePage(scope);
  const [goalsPage, members, discovery, locale, timeZone] = await Promise.all([
    walkGoalsPage((cursor) =>
      call(listGoalsPage, {
        namespace: page.namespace.id,
        space: page.space.id,
        order: query.order,
        limit: 100,
        cursor,
      }),
    ),
    !page.closed && page.space.role !== "viewer"
      ? walkMembers(page.namespace.id, page.space.id, false)
      : Promise.resolve([]),
    host.slots.spaceBanner ? readDiscovery() : undefined,
    getLocale(),
    readFrameTimeZone(),
  ]);
  return {
    kind: "open" as const,
    ...page,
    query,
    items: goalsPage.items,
    serverCanSet: goalsPage.first.can_set,
    members: members
      .filter((m) => authorizedRole(m) !== "viewer")
      .map((m) => ({ id: m.person.id, name: m.person.name })),
    discovery,
    locale,
    // The server checks a due date against the UTC day, but starts a period on the owner's day.
    today: new Date().toISOString().slice(0, 10),
    periodToday: formats(locale, timeZone).isoDay(new Date()),
  };
}

async function GoalsPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("goals");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [scope, search] = await Promise.all([params, searchParams]);
    return readGoalsRoute(scope, search);
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;
  const {
    namespace,
    space,
    closed,
    navigation,
    query,
    items,
    serverCanSet,
    members,
    discovery,
    locale,
    today,
    periodToday,
  } = result.value;
  redirectToCurrentSpace(address, "goals", await params, space);
  const scene = {
    namespace: namespace.slug,
    spaceId: space.id,
    spaceSlug: space.slug,
    navigation,
  };
  const canSet =
    Boolean(namespace.person_id) &&
    serverCanSet &&
    canActInSpace({ role: space.role, closed }) &&
    namespace.permissions.has("write_content");
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <GoalsClient
        key={viewStateKey(namespace.id, space.id)}
        namespaceId={namespace.id}
        spaceName={space.name}
        scene={scene}
        webBase={host.bases.web}
        reader={space.caller_person}
        readerId={namespace.person_id ?? ""}
        goals={items.map((item) =>
          projectGoalSummary(item, scene, host.bases.web, locale),
        )}
        members={members}
        today={today}
        periodToday={periodToday}
        query={query}
        canSet={canSet}
        openNew={query.new === "1" && canSet}
        closed={Boolean(closed)}
        spaceBanner={
          discovery &&
          host.slots.spaceBanner?.(
            slotContext(
              discovery,
              namespace,
              { id: space.id, slug: space.slug },
              locale,
            ),
          )
        }
      />
    </>
  );
}

export default withAreas(
  [
    "web.goalPages",
    "web.goals",
    "ui.goals",
    "ui.charts",
    "web.spaces",
    "ui.spaces",
  ],
  GoalsPage,
);
