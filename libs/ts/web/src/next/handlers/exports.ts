import { host } from "@host";
import { NextResponse } from "next/server";
import { z } from "zod";

import { getExportContent } from "../../api/exports";
import { liveSlug } from "../../live/scope";
import { routePath } from "../../routes";
import { addressHeader, webAddress } from "../../server/address";
import { stream, WebApiError } from "../../server/caller";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import { withEndedNotice } from "../../server/gate";
import {
  getViewer,
  sessionRefusalAddress,
  signInAddress,
} from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const querySchema = z
  .object({
    namespace: liveSlug,
    space: liveSlug.optional(),
    // The namespace the tab shows, where it isn't the export's own.
    shown: liveSlug.optional(),
  })
  .strict();

const refusalNotices = new Map([
  ["export.expired", "export.expired"],
  ["export.not_starter", "export.refused"],
  ["export.voided", "export.voided"],
  ["not_found.generic", "export.refused"],
]);

const copiedHeaders = [
  "content-type",
  "content-length",
  "content-disposition",
] as const;

export async function GET(
  request: Request,
  { params }: { params: Promise<{ export: string }> },
): Promise<Response> {
  const url = new URL(request.url);
  const address =
    request.headers.get(addressHeader) ?? `${url.pathname}${url.search}`;
  let refused: URL | undefined;

  try {
    if (!(await getViewer())) {
      const signIn = await withEndedNotice(signInAddress(host.bases, address));
      return NextResponse.redirect(signIn, {
        status: 303,
        headers: privateHeaders,
      });
    }

    const { export: id } = await params;
    const search = url.searchParams;
    if (
      !id ||
      id === "." ||
      id === ".." ||
      /[/\\\p{Cc}]/u.test(id) ||
      search.getAll("namespace").length > 1 ||
      search.getAll("space").length > 1 ||
      search.getAll("shown").length > 1
    ) {
      return emptyResponse(400);
    }

    const query = querySchema.safeParse(Object.fromEntries(search));
    if (!query.success) return emptyResponse(400);
    const { namespace } = query.data;
    // A space's settings open to its leads only, so every refusal lands on the reader's own.
    refused = webAddress(host.bases, routePath("settings"));
    refused.searchParams.set("namespace", query.data.shown ?? namespace);

    const upstream = await stream(
      getExportContent,
      { namespace, export: id },
      request,
    );
    const headers = new Headers(privateHeaders);
    for (const name of copiedHeaders) {
      const value = upstream.headers.get(name);
      if (value !== null) headers.set(name, value);
    }
    headers.set("X-Content-Type-Options", "nosniff");
    headers.set("Content-Security-Policy", "sandbox");
    return new Response(upstream.body, { status: upstream.status, headers });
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

    const notice =
      error instanceof WebApiError && error.kind === "problem"
        ? error.code === "export.voided" &&
          error.members?.cause === "space_deleted"
          ? "export.voided_space_deleted"
          : refusalNotices.get(error.code)
        : undefined;
    if (refused && notice) {
      refused.searchParams.set("notice", notice);
      return NextResponse.redirect(refused, {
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
