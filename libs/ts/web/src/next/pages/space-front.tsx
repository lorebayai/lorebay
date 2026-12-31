import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { getPersonRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { call } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { redirectWithPageQuery } from "../../server/page-routes";
import { readSpaceAddress } from "../../server/space";
import { Opening } from "../../shell/opening";
import { RecentVisit } from "../../shell/recent-visits";
import {
  basedRouteHref,
  firstSpaceSection,
  routeIsVisible,
  viewStateKey,
} from "../../shell/route-navigation";
import { Messages, withAreas } from "../messages";
import { DrawnNamespace } from "../layouts/current-namespace";
import { FocusedRequestClient } from "./focused-request-client";
import LinkNoticePage from "./link-notice";
import { readOverview } from "./overview";
import { OverviewClient } from "./overview-client";
import { type Search } from "./query-values";
import { guardedRead } from "./read-guard";
import {
  type FocusedRequestModel,
  opensOnOverview,
  projectFocusedRequest,
} from "./request-projection";
import {
  noteMovedSpace,
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

export const generateMetadata = pageTitleMetadata("space_overview");

type Params = { namespace: string; space: string };

/** The request `?request=` names, a key typed in lower case spelled right; else not found. */
function requestRef(value: Search[string]): string {
  const ref = getPersonRequest.input.shape.request.safeParse(
    typeof value === "string" ? value.replace(/^r-/u, "R-") : value,
  );
  if (!ref.success) notFound();
  return ref.data;
}

// Read apart from the page, so that an outage here leaves the Overview on screen.
async function readAskedRequest(
  address: string,
  { namespace, space }: Params,
  written: Search[string],
  page: Awaited<ReturnType<typeof readSpacePage>>,
): Promise<{
  ref: string;
  readAt: number;
  model?: FocusedRequestModel;
  failure?: { detail?: string };
}> {
  const request = requestRef(written);
  const scope = { namespace, space: page.space.slug };
  const readAt = Date.now();
  const read = await guardedRead(address, () =>
    call(getPersonRequest, { ...scope, request }),
  );
  if (read.kind === "failed")
    return { ref: request, readAt, failure: { detail: read.detail } };
  const req = read.value;
  if (req.space?.id !== page.space.id) notFound();
  const key = req.key ?? req.id;
  const elsewhere = !opensOnOverview(req, page.navigation);
  if (elsewhere || written !== key || space !== page.space.slug) {
    const target = webAddress(
      host.bases,
      elsewhere
        ? routePath("request", { ...scope, key })
        : routePath("space", scope),
    );
    if (!elsewhere) target.searchParams.set("request", key);
    noteMovedSpace(target, space, page.space);
    redirectWithPageQuery(host.bases.web, target.href, address, ["request"]);
  }
  const model = projectFocusedRequest(await getTranslations(), req, {
    webBase: host.bases.web,
    locale: await getLocale(),
    now: readAt,
    timeZone: await readFrameTimeZone(),
    namespace: page.namespace.slug,
    namespaceId: page.namespace.id,
    reader: page.namespace.person_id,
  });
  // The drawer stands on the space's own page, so a link to it is no use.
  return { ref: key, readAt, model: { ...model, space: undefined } };
}

/** A space's bare address: its Overview where released, with any asked request beside it; else a redirect or the link notice. */
async function SpaceFrontPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const [{ namespace, space }, search] = await Promise.all([
    params,
    searchParams,
  ]);
  // There or not, as `isBareSpaceRoute` reads the address: empty or repeated is not absent.
  const request =
    search.request === undefined ? undefined : requestRef(search.request);
  const result = await guardedRead(address, async () => {
    const access = await gate("space");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const record = await readSpaceAddress(namespace, space, !request);
    if (!("caller_person" in record)) return { kind: "join" } as const;
    const page = await readSpacePage({ namespace, space: record.slug });
    const { released } = page.navigation;
    const drawsOverview =
      released.has("overview") &&
      (!request || isReleased("focused_view", released)) &&
      routeIsVisible(page.navigation, "space");
    // Before the Overview's reads, so that a redirect doesn't wait for them.
    const asked =
      drawsOverview && request
        ? await readAskedRequest(
            address,
            { namespace, space },
            search.request,
            page,
          )
        : undefined;
    const overview = drawsOverview
      ? await readOverview(page, access.viewer?.userId ?? "")
      : undefined;
    return { kind: "open", record, page, asked, overview } as const;
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") {
    // The request's own page sends on to the Inbox or draws the notice itself.
    if (request) {
      const target = webAddress(
        host.bases,
        routePath("request", { namespace, space, key: request }),
      );
      redirectWithPageQuery(host.bases.web, target.href, address, ["request"]);
    }
    return <LinkNoticePage />;
  }
  // The space layout draws the join offer here, and a redirect would skip it.
  if (result.value.kind === "join") return null;
  const { record, page, asked, overview } = result.value;
  const { navigation } = page;
  if (overview) {
    redirectToCurrentSpace(address, "space", { namespace, space }, record);
    const scope = { namespace: page.namespace.slug, space: record.slug };
    const t = await getTranslations();
    return (
      <>
        <DrawnNamespace id={page.namespace.id} address={address} />
        <OverviewClient
          key={record.id}
          {...overview}
          requestOpen={Boolean(asked)}
          // A drawer can refresh after a decision even on a host without live hints.
          requestReadAt={
            isReleased("live", navigation.released) ? undefined : asked?.readAt
          }
        />
        {asked?.model ? (
          <Opening
            namespace={page.namespace.id}
            space={page.space.id}
            object={{ kind: "request", id: asked.model.id }}
          />
        ) : (
          <RecentVisit
            kind="space"
            id={page.space.id}
            spaceId={page.space.id}
          />
        )}
        {asked && (
          <Messages
            areas={[
              "ui.diffView",
              "web.knowledge",
              "web.focusedRequest",
              "web.requestReview",
            ]}
          >
            <FocusedRequestClient
              key={viewStateKey(page.namespace.id, page.space.id, asked.ref)}
              variant="drawer"
              model={asked.model}
              closed={page.closed}
              failure={asked.failure}
              navigation={navigation}
              // The row was drawn again on the way here, so focus returns to it by address.
              finalFocus={`a[href$="/requests/${asked.ref}"]`}
              back={{
                href:
                  basedRouteHref(host.bases.web, "space", scope) ??
                  routePath("space", scope),
                label: t("web.pageServer.overview.backToOverview"),
              }}
            />
          </Messages>
        )}
      </>
    );
  }
  const route = request
    ? "request"
    : firstSpaceSection(
        navigation,
        record.role === "owner" || record.role === "admin",
      );
  if (!route) return <LinkNoticePage />;
  const target = webAddress(
    host.bases,
    routePath(route, {
      namespace,
      space: record.slug,
      ...(request ? { key: request } : {}),
    }),
  );
  noteMovedSpace(target, space, record);
  redirectWithPageQuery(host.bases.web, target.href, address, ["request"]);
}

export default withAreas(
  [
    "ui.agentWidgets",
    "ui.charts",
    "web.connectAi",
    "ui.files",
    "ui.homeWidgets",
    "ui.goals",
    "web.requestPages",
    "requests",
    "spaceOverview",
    "spaces",
    "ui.widgetPatterns",
    "ui.widgets",
  ],
  SpaceFrontPage,
);
