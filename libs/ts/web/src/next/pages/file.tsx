import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import { z } from "zod";

import { getSpaceFile, listSpaceFiles } from "../../api/files";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { FileClient } from "./file-client";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

type Params = { namespace: string; space: string; path: string[] };

const fileKeyPattern = /^F-[1-9][0-9]*$/iu;

function isKeyOrId(path: string): boolean {
  return fileKeyPattern.test(path) || z.uuid().safeParse(path).success;
}

async function readFileRoute({ namespace, space, path }: Params) {
  const rawPath = path.join("/");
  if (!rawPath) notFound();

  if (isKeyOrId(rawPath)) {
    const [page, file, timeZone] = await Promise.all([
      readSpacePage({ namespace, space }),
      call(getSpaceFile, { namespace, space, file: rawPath }),
      readFrameTimeZone(),
    ]);
    if (file.space.id !== page.space.id || !file.task) notFound();
    return {
      kind: "open",
      ...page,
      file,
      rawPath,
      readAt: Date.now(),
      timeZone,
    } as const;
  }

  const [page, listed, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    call(listSpaceFiles, { namespace, space, name: rawPath, limit: 1 }),
    readFrameTimeZone(),
  ]);
  const summary = listed.items[0]?.files[0];
  if (!summary) notFound();

  const file = await call(getSpaceFile, {
    namespace,
    space,
    file: summary.id,
  });
  if (
    file.space.id !== page.space.id ||
    !file.task ||
    file.link ||
    file.name !== rawPath
  )
    notFound();

  return {
    kind: "open",
    ...page,
    file,
    rawPath,
    readAt: Date.now(),
    timeZone,
  } as const;
}

export async function FileRoute({
  params,
  layout,
}: {
  params: Promise<Params>;
  layout: "page" | "panel";
}) {
  const address = await requestAddress();
  const resolved = await params;
  const result = await guardedRead(address, async () => {
    const access = await gate("file");
    if (access.kind === "notice") return { kind: "notice" } as const;
    return readFileRoute(resolved);
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const { namespace, space, navigation, file, rawPath, readAt, timeZone } =
    result.value;

  const canonicalPath = file.link ? file.key : file.name;
  if (rawPath !== canonicalPath) {
    const target = webAddress(
      host.bases,
      routePath("file", {
        namespace: namespace.slug,
        space: space.slug,
        path: canonicalPath,
      }),
    );
    target.search = new URL(address, host.bases.web).search;
    redirect(target.href);
  }
  redirectToCurrentSpace(
    address,
    "file",
    { ...resolved, path: canonicalPath },
    space.slug,
  );

  return (
    <>
      {layout === "page" && (
        <DrawnNamespace id={namespace.id} address={address} />
      )}
      <FileClient
        key={viewStateKey(namespace.id, space.id, file.id)}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        reader={namespace.person_id ?? space.caller_person}
        file={file}
        readAt={readAt}
        timeZone={timeZone}
        layout={layout}
      />
    </>
  );
}

export default async function FilePage({
  params,
}: {
  params: Promise<Params>;
}) {
  return FileRoute({ params, layout: "page" });
}
