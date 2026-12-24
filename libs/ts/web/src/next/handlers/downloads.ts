import { host } from "@host";
import { NextResponse } from "next/server";
import { z } from "zod";

import { fileVersionSelector } from "../../api/files";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { routePath } from "../../routes";
import { addressHeader, webAddress } from "../../server/address";
import { WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import { withEndedNotice } from "../../server/gate";
import {
  getViewer,
  sessionRefusalAddress,
  signInAddress,
} from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";
import { isDeletedVersion, streamFileContent } from "./file-content";

const querySchema = z
  .object({
    namespace: liveSlug,
    space: liveSlug,
    v: fileVersionSelector.optional(),
  })
  .strict();

export async function GET(
  request: Request,
  { params }: { params: Promise<{ version: string }> },
): Promise<Response> {
  const url = new URL(request.url);
  const address =
    request.headers.get(addressHeader) ?? `${url.pathname}${url.search}`;
  let target: (z.output<typeof querySchema> & { version: string }) | undefined;

  try {
    if (!(await getViewer())) {
      return NextResponse.redirect(
        await withEndedNotice(signInAddress(host.bases, address, "sign_in")),
        { status: 303, headers: privateHeaders },
      );
    }

    const { version } = await params;
    const search = url.searchParams;
    if (
      !version ||
      version === "." ||
      version === ".." ||
      /[/\\\p{Cc}]/u.test(version) ||
      search.getAll("namespace").length > 1 ||
      search.getAll("space").length > 1 ||
      search.getAll("v").length > 1
    ) {
      return emptyResponse(400);
    }

    const query = querySchema.safeParse(Object.fromEntries(search));
    if (!query.success) return emptyResponse(400);

    target = { version, ...query.data };

    if (!isReleased("space_pages", await readReleasedSurfaces())) {
      return emptyResponse(404);
    }

    return await streamFileContent({ ...query.data, file: version }, request);
  } catch (error) {
    const refusal = sessionRefusalAddress(host.bases, error, address);
    if (refusal) {
      const response = NextResponse.redirect(refusal, {
        status: 303,
        headers: privateHeaders,
      });
      const challenge = freshChallengeCookie(error);
      if (challenge) response.cookies.set(challenge);
      return response;
    }

    if (
      target &&
      error instanceof WebApiError &&
      error.kind === "problem" &&
      (error.code === "not_found.generic" ||
        error.status === 403 ||
        isDeletedVersion(error))
    ) {
      const redirectTarget = webAddress(
        host.bases,
        routePath("file", {
          namespace: target.namespace,
          space: target.space,
          path: target.version,
        }),
      );
      if (target.v !== undefined)
        redirectTarget.searchParams.set("v", target.v);
      return NextResponse.redirect(redirectTarget, {
        status: 303,
        headers: privateHeaders,
      });
    }

    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      error.status === 503 &&
      error.code === "storage.keys_unavailable"
    ) {
      const headers = new Headers(privateHeaders);
      if (error.retryAfter) headers.set("Retry-After", error.retryAfter);
      return new Response(null, { status: 503, headers });
    }

    return readFailure(error);
  }
}
