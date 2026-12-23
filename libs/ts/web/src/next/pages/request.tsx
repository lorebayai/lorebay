import { getLocale, getTranslations } from "next-intl/server";
import { host } from "@host";
import { notFound } from "next/navigation";

import { getPersonRequest } from "../../api/requests";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { redirectWithPageQuery } from "../../server/page-routes";
import { call } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { isAgentJoinRequest } from "../../tables/request-name";
import { isKnowledgeProposal } from "../../tables/request-notice";
import { basedRouteHref, viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { FocusedRequestClient } from "./focused-request-client";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  isSupportedFocusedRequest,
  projectFocusedRequest,
} from "./request-projection";
import { noteMovedSpace, readSpacePage, SpacePageFailure } from "./space-page";

type Params = { namespace: string; space: string; key: string };

async function readRequestPage({ namespace, space, key }: Params) {
  const access = await gate("request");
  if (access.kind === "notice") return { kind: "notice" } as const;
  if (!getPersonRequest.input.shape.request.safeParse(key).success) {
    notFound();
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

  const { page, req, now, timeZone } = result.value;
  if (req.space && req.space.id !== page.space.id) notFound();
  const requestKey = req.key ?? req.id;
  const scope = { namespace: page.namespace.slug, space: page.space.slug };

  let target: URL | undefined;
  const [only] = req.proposals;
  const unpublished =
    only?.action === "create" &&
    (only.status === "rejected" || only.status === "withdrawn");
  if (
    (req.target?.kind === "entry" || req.target?.kind === "knowledge") &&
    req.target.path &&
    req.proposals.length === 1 &&
    !unpublished
  ) {
    target = webAddress(
      host.bases,
      routePath("knowledge", { ...scope, path: req.target.path }),
    );
    target.searchParams.set("request", requestKey);
  } else if (isKnowledgeProposal(req) || req.proposals.length > 0) {
    const taskKey = req.task && !unpublished ? req.task.key : undefined;
    target = taskKey
      ? webAddress(host.bases, routePath("task", { ...scope, key: taskKey }))
      : webAddress(host.bases, routePath("knowledge", scope));
    if (!taskKey) target.searchParams.set("view", "review");
    target.searchParams.set("request", requestKey);
  } else {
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

  // The request page draws neither an agent's join nor a goal's decision.
  if (!target && !isSupportedFocusedRequest(req)) {
    if (!isAgentJoinRequest(req) && req.target?.kind !== "goal") notFound();
    const inbox = webAddress(host.bases, routePath("inbox"));
    // TODO(#1525): pass the namespace's ID once `?namespace=` takes one.
    inbox.searchParams.set("namespace", scope.namespace);
    // A request key is unique only within its space.
    inbox.searchParams.set("request", req.id);
    redirectWithPageQuery(host.bases.web, inbox.href, address);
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
  const model = projectFocusedRequest(await getTranslations(), req, {
    webBase: host.bases.web,
    locale: await getLocale(),
    now,
    timeZone,
    namespace: page.namespace.slug,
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
        navigation={page.navigation}
        back={{ href: backHref, label: `Back to ${page.space.name}` }}
      />
    </>
  );
}

export default withAreas(["agents", "files", "goals", "requests"], RequestPage);
