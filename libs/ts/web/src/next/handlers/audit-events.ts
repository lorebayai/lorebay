import { formats } from "@lorebay/ui/format";
import { getLocale } from "next-intl/server";
import { exportAuditEvents } from "../../api/audit";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { stream, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { getViewer } from "../../server/session";
import { auditInput, auditQuery } from "../pages/audit-query";
import type { Search } from "../pages/query-values";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const csvHeaders = [
  "Content-Type",
  "Content-Disposition",
  "X-Content-Type-Options",
  "Content-Security-Policy",
  "Lorebay-Hidden-Events",
  "Lorebay-Hidden-Private-Spaces",
] as const;

function searchRecord(params: URLSearchParams): Search {
  const record: Record<string, string | string[]> = {};
  for (const key of new Set(params.keys())) {
    const values = params.getAll(key);
    const single = values.length === 1 ? values[0] : undefined;
    record[key] = single ?? values;
  }
  return record;
}

export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const params = new URL(request.url).searchParams;
    const namespaces = params.getAll("namespace");
    const namespace = namespaces.length === 1 ? namespaces[0] : undefined;
    if (!namespace || !liveSlug.safeParse(namespace).success)
      return emptyResponse(400);
    if (!isReleased("audit_log", await readReleasedSurfaces()))
      return emptyResponse(404);

    const format = formats(await getLocale(), await readFrameTimeZone());
    const today = format.isoDay(Date.now());
    const query = auditQuery(searchRecord(params));
    const upstream = await stream(
      exportAuditEvents,
      { namespace, ...auditInput(query, today, format.timeZone) },
      request,
    );
    const contentType = upstream.headers.get("Content-Type");
    if (
      !upstream.body ||
      !contentType ||
      contentType.split(";")[0]?.trim().toLowerCase() !== "text/csv"
    ) {
      void upstream.body?.cancel().catch(() => undefined);
      return emptyResponse(502);
    }

    const headers = new Headers(privateHeaders);
    for (const name of csvHeaders) {
      const value = upstream.headers.get(name);
      if (value !== null) headers.set(name, value);
    }
    return new Response(upstream.body, {
      status: upstream.status,
      headers,
    });
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      error.status === 403
    ) {
      return Response.json(
        { detail: error.detail ?? "" },
        { status: 403, headers: privateHeaders },
      );
    }
    return readFailure(error);
  }
}
