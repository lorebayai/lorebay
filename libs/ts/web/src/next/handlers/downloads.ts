import { host } from "@host";
import { NextResponse } from "next/server";
import { z } from "zod";

import { getFileContent } from "../../api/files";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { routePath } from "../../routes";
import { addressHeader, webAddress } from "../../server/address";
import { stream, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import {
  getViewer,
  sessionRefusalAddress,
  signInAddress,
} from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const querySchema = z
  .object({
    namespace: liveSlug,
    space: liveSlug,
  })
  .strict();

const copiedHeaders = [
  "content-type",
  "content-length",
  "content-disposition",
] as const;

export async function GET(
  request: Request,
  { params }: { params: Promise<{ version: string }> },
): Promise<Response> {
  const url = new URL(request.url);
  const address =
    request.headers.get(addressHeader) ?? `${url.pathname}${url.search}`;

  try {
    if (!(await getViewer())) {
      return NextResponse.redirect(
        signInAddress(host.bases, address, "sign_in"),
        { status: 303, headers: privateHeaders },
      );
    }

    const { version } = await params;
    const search = url.searchParams;
    if (
      !version ||
      search.getAll("namespace").length > 1 ||
      search.getAll("space").length > 1
    ) {
      return emptyResponse(400);
    }

    const query = querySchema.safeParse(Object.fromEntries(search));
    if (!query.success) return emptyResponse(400);

    if (!isReleased("space_pages", await readReleasedSurfaces())) {
      return emptyResponse(404);
    }

    const upstream = await stream(
      getFileContent,
      {
        namespace: query.data.namespace,
        space: query.data.space,
        file: version,
      },
      request,
    );

    const headers = new Headers();
    for (const name of copiedHeaders) {
      const value = upstream.headers.get(name);
      if (value !== null) headers.set(name, value);
    }
    headers.set("Cache-Control", "private, no-store");
    headers.set("X-Content-Type-Options", "nosniff");
    headers.set("Content-Security-Policy", "sandbox");
    return new Response(upstream.body, { status: upstream.status, headers });
  } catch (error) {
    const refusal = sessionRefusalAddress(host.bases, error, address);
    if (refusal) {
      return NextResponse.redirect(refusal, {
        status: 303,
        headers: privateHeaders,
      });
    }

    const { version } = await params;
    const namespace = url.searchParams.get("namespace") ?? "";
    const space = url.searchParams.get("space") ?? "";
    const query = querySchema.safeParse({ namespace, space });
    if (
      query.success &&
      version &&
      error instanceof WebApiError &&
      error.kind === "problem" &&
      (error.code === "not_found.generic" ||
        error.status === 403 ||
        (error.status === 409 && error.code === "file.version_deleted"))
    ) {
      const target = webAddress(
        host.bases,
        routePath("file", {
          namespace: query.data.namespace,
          space: query.data.space,
          path: version,
        }),
      );
      return NextResponse.redirect(target, {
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
