import { host } from "@host";
import { notFound, redirect } from "next/navigation";

import { getKnowledgeRequest } from "../../api/knowledge";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { gate } from "../../server/gate";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { readSpacePage, SpacePageFailure } from "./space-page";

type Params = { namespace: string; space: string; key: string };

export default async function RequestPage({
  params,
}: {
  params: Promise<Params>;
}) {
  const address = await requestAddress();
  const { namespace, space, key } = await params;
  const result = await guardedRead(address, async () => {
    const access = await gate("request");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [page, req] = await Promise.all([
      readSpacePage({ namespace, space }),
      call(getKnowledgeRequest, { namespace, space, request: key }),
    ]);
    return { kind: "open", page, req } as const;
  });

  if (result.kind === "failed") {
    return <SpacePageFailure address={address} detail={result.detail} />;
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const { page, req } = result.value;
  const requestKey = req.key ?? req.id;
  const scope = { namespace: page.namespace.slug, space: page.space.slug };

  let target: URL;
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
  } else if (req.kind === "proposal" || req.proposals.length > 0) {
    target = webAddress(host.bases, routePath("knowledge", scope));
    target.searchParams.set("view", "review");
    target.searchParams.set("request", requestKey);
  } else if (req.target?.kind === "task" && req.target.key) {
    target = webAddress(
      host.bases,
      routePath("task", { ...scope, key: req.target.key }),
    );
    target.searchParams.set("request", requestKey);
  } else {
    notFound();
  }

  redirect(target.href);
}
