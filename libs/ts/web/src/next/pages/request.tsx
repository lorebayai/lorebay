import { getLocale, getTranslations } from "next-intl/server";
import { host } from "@host";
import { notFound } from "next/navigation";
import { pageTitleMetadata } from "../page-metadata";

import { getPersonRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { redirectWithPageQuery } from "../../server/page-routes";
import { call } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { filled, slotContext } from "../../slots";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { isKnowledgeProposal } from "../../tables/request-notice";
import { basedRouteHref, viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { FocusedRequestClient } from "./focused-request-client";
import LinkNoticePage from "./link-notice";
import { inboxAddress } from "./notice-namespace";
import { guardedRead } from "./read-guard";
import {
  isSupportedFocusedRequest,
  opensOnOverview,
  projectFocusedRequest,
} from "./request-projection";
import { noteMovedSpace, readSpacePage, SpacePageFailure } from "./space-page";

export const generateMetadata = pageTitleMetadata("request");

type Params = { namespace: string; space: string; key: string };

async function readRequestPage({ namespace, space, key }: Params) {
  const access = await gate("request");
  if (!getPersonRequest.input.shape.request.safeParse(key).success) {
    notFound();
  }
  if (access.kind === "notice") {
    // Without space pages, the Inbox is the other place to decide.
    if (!isReleased("inbox", await readReleasedSurfaces()))
      return { kind: "notice" } as const;
    const { id } = await call(getPersonRequest, {
      namespace,
      space,
      request: key,
    });
    const record = await pageNamespace();
    return { kind: "inbox", href: inboxAddress(record.id, id).href } as const;
  }
  const [page, req, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    call(getPersonRequest, { namespace, space, request: key }),
    readFrameTimeZone(),
  ]);
  return { kind: "open", page, req, now: Date.now(), timeZone } as const;
}

async function RequestPage({ params }: { params: Promise<Params> }) {
  const address = await requestAddress();
  const { namespace, space, key } = await params;
  const result = await guardedRead(address, () =>
    readRequestPage({ namespace, space, key }),
  );

  if (result.kind === "failed") {
    return <SpacePageFailure address={address} detail={result.detail} />;
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "inbox")
    redirectWithPageQuery(host.bases.web, result.value.href, address);

  const { page, req, now, timeZone } = result.value;
  if (req.space && req.space.id !== page.space.id) notFound();
  const requestKey = req.key ?? req.id;
  const scope = { namespace: page.namespace.slug, space: page.space.slug };
  const { released } = page.navigation;
  // Task and Knowledge pages open a request only in the focused view.
  const focused = isReleased("focused_view", released);

  let target: URL | undefined;
  const [only] = req.proposals;
  const unpublished =
    only?.action === "create" &&
    (only.status === "rejected" || only.status === "withdrawn");
  const pending = req.status === "pending";
  const approvedDeletion =
    only?.action === "delete" && only.status === "approved";
  if (
    focused &&
    (req.target?.kind === "entry" || req.target?.kind === "knowledge") &&
    req.target.path &&
    req.proposals.length === 1 &&
    !unpublished
  ) {
    target = webAddress(
      host.bases,
      routePath("knowledge", {
        ...scope,
        path: approvedDeletion ? `${req.target.path}/history` : req.target.path,
      }),
    );
    if (
      !approvedDeletion ||
      req.resolution?.relay ||
      page.space.role === "owner"
    )
      target.searchParams.set("request", requestKey);
  } else if (
    focused &&
    (isKnowledgeProposal(req) || req.proposals.length > 0)
  ) {
    const taskKey =
      req.task && !unpublished && (pending || page.space.role !== "owner")
        ? req.task.key
        : undefined;
    target = taskKey
      ? webAddress(host.bases, routePath("task", { ...scope, key: taskKey }))
      : webAddress(host.bases, routePath("knowledge", scope));
    if (!taskKey) target.searchParams.set("view", "review");
    target.searchParams.set("request", requestKey);
  } else if (focused) {
    const taskKey =
      req.task?.key ?? (req.target?.kind === "task" ? req.target.key : null);
    if (taskKey) {
      target = webAddress(
        host.bases,
        routePath("task", { ...scope, key: taskKey }),
      );
      target.searchParams.set("request", requestKey);
    }
  }

  if (!target && opensOnOverview(req, page.navigation)) {
    target = webAddress(host.bases, routePath("space", scope));
    target.searchParams.set("request", requestKey);
  }

  // The request page draws questions and approvals only.
  if (!target && !isSupportedFocusedRequest(req)) {
    if (!isReleased("inbox", released)) return <LinkNoticePage />;
    redirectWithPageQuery(
      host.bases.web,
      inboxAddress(page.namespace.id, req.id).href,
      address,
    );
  }

  if (target) {
    noteMovedSpace(target, space, page.space);
    redirectWithPageQuery(host.bases.web, target.href, address);
  }

  if (key !== requestKey || space !== page.space.slug) {
    const canonical = webAddress(
      host.bases,
      routePath("request", {
        ...scope,
        key: requestKey,
      }),
    );
    noteMovedSpace(canonical, space, page.space);
    redirectWithPageQuery(host.bases.web, canonical.href, address);
  }
  const [locale, discovery] = await Promise.all([getLocale(), readDiscovery()]);
  const slotCtx = slotContext(discovery, page.namespace, page.space, locale);
  const detailsValue = await Promise.resolve(
    host.slots.inboxPaneDetails?.(slotCtx, { id: req.id, key: req.key ?? "" }),
  ).catch(() => undefined);
  const inboxPaneDetails = filled(detailsValue) ? detailsValue : undefined;
  const t = await getTranslations();
  const model = projectFocusedRequest(t, req, {
    webBase: host.bases.web,
    locale,
    now,
    timeZone,
    namespace: page.namespace.slug,
    namespaceId: page.namespace.id,
    reader: page.namespace.person_id,
  });
  const backHref =
    basedRouteHref(host.bases.web, "space", scope) ?? routePath("space", scope);
  return (
    <>
      <DrawnNamespace id={page.namespace.id} address={address} />
      <FocusedRequestClient
        key={viewStateKey(page.namespace.id, page.space.id, req.id)}
        variant="page"
        model={model}
        closed={page.closed}
        navigation={page.navigation}
        inboxPaneDetails={inboxPaneDetails}
        back={{
          href: backHref,
          label: t("web.focusedRequest.focused.backToSpace", {
            name: `\u2068${page.space.name}\u2069`,
          }),
        }}
      />
    </>
  );
}

export default withAreas(
  [
    "ui.diffView",
    "ui.files",
    "goals",
    "web.knowledge",
    "web.focusedRequest",
    "web.requestReview",
    "requests",
    "spaces",
  ],
  RequestPage,
);
