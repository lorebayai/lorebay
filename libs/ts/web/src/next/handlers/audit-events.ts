import { host } from "@host";
import { formats } from "@lorebay/ui/format";
import { getTranslations } from "next-intl/server";
import { exportAuditEvents, listAuditEvents } from "../../api/audit";
import { getNamespace } from "../../api/namespaces";
import type { Person } from "../../api/people";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import { call, stream, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readAllSpaces, readFrameTimeZone } from "../../server/frame";
import {
  modeShows,
  personalFrameMode,
  visibleModeEntries,
} from "../../server/frame-counts";
import { readAllPeople } from "../../server/people-data";
import { requestLocale } from "../../server/request-locale";
import { getViewer, sessionRefusalAddress } from "../../server/session";
import type { RouteNavigation } from "../../shell/route-navigation";
import { auditEvent } from "../pages/audit-projection";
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

const varyHeaders = { ...privateHeaders, Vary: "Accept" };

function searchRecord(params: URLSearchParams): Search {
  const record: Record<string, string | string[]> = {};
  for (const key of new Set(params.keys())) {
    const values = params.getAll(key);
    const single = values.length === 1 ? values[0] : undefined;
    record[key] = single ?? values;
  }
  return record;
}

function qualityOf(params: readonly string[]): number {
  for (const param of params) {
    const [key, value] = param.split("=").map((part) => part.trim());
    if (key?.toLowerCase() === "q") {
      const parsed = Number(value);
      return Number.isFinite(parsed) && parsed >= 0 && parsed <= 1 ? parsed : 0;
    }
  }
  return 1;
}

function prefersJson(acceptHeader: string | null): boolean {
  if (!acceptHeader) return false;
  let jsonQ = 0;
  let csvQ = 0;
  for (const entry of acceptHeader.split(",")) {
    const [typePart, ...params] = entry.split(";");
    const media = typePart?.trim().toLowerCase();
    if (media === "application/json") {
      jsonQ = Math.max(jsonQ, qualityOf(params));
    } else if (media === "text/csv") {
      csvQ = Math.max(csvQ, qualityOf(params));
    }
  }
  return jsonQ > 0 && jsonQ > csvQ;
}

function parseCursor(
  params: URLSearchParams,
): { ok: true; cursor?: string } | { ok: false } {
  const values = params.getAll("cursor");
  if (values.length === 0) return { ok: true };
  if (values.length > 1) return { ok: false };
  const cursor = values[0]?.trim();
  return cursor ? { ok: true, cursor } : { ok: false };
}

function withVary(response: Response): Response {
  const headers = new Headers(response.headers);
  headers.set("Vary", "Accept");
  return new Response(response.body, {
    status: response.status,
    headers,
  });
}

async function handleJson(
  request: Request,
  namespace: string,
  params: URLSearchParams,
): Promise<Response> {
  const parsedCursor = parseCursor(params);
  if (!parsedCursor.ok) return withVary(emptyResponse(400));

  const [found, discovery, released, locale, timeZone, t] = await Promise.all([
    call(getNamespace, { namespace }),
    readDiscovery(),
    readReleasedSurfaces(),
    requestLocale(request.headers),
    readFrameTimeZone(),
    getTranslations(),
  ]);
  const language = locale ?? "en";
  if (
    found.kind === "personal" ||
    !modeShows(discovery, found, language, "audit_log")
  ) {
    return withVary(emptyResponse(404));
  }

  const permissions = new Set(found.permissions);
  const format = formats(language, timeZone);
  const today = format.isoDay(Date.now());
  const query = auditQuery(searchRecord(params));
  const filter = auditInput(query, today, format.timeZone);
  const { largeRows, auditRows } = getConfig().lists;
  const limit = Math.min(largeRows, auditRows);
  const readSpaces =
    isReleased("space_pages", released) && permissions.has("read_content");

  const [answer, people, listedSpaces] = await Promise.all([
    call(listAuditEvents, {
      namespace: found.id,
      ...filter,
      limit,
      ...(parsedCursor.cursor !== undefined
        ? { cursor: parsedCursor.cursor }
        : {}),
    }),
    readAllPeople(found.id).catch((error: unknown) => {
      if (sessionRefusalAddress(host.bases, error, "/")) throw error;
      return [] as Person[];
    }),
    readSpaces
      ? readAllSpaces(found.id).catch((error: unknown) => {
          if (sessionRefusalAddress(host.bases, error, "/")) throw error;
          return [];
        })
      : Promise.resolve([]),
  ]);

  const reader = { ...found, permissions };
  const restrictedTo = visibleModeEntries(
    personalFrameMode(discovery, reader, language),
  );
  const navigation: RouteNavigation = {
    released,
    namespace: found.slug,
    namespaceId: found.id,
    permissions,
    restrictedTo,
    spaces: listedSpaces.map(({ id, slug, role }) => ({
      id,
      href: webAddress(
        host.bases,
        routePath("space", { namespace: found.slug, space: slug }),
      ).href,
      lead: role === "owner" || role === "admin",
    })),
  };
  const peopleMap = new Map(people.map((person) => [person.id, person]));
  const items = answer.items.map((item) =>
    auditEvent(t, item, {
      organization: found.slug,
      navigation,
      webBase: host.bases.web,
      people: peopleMap,
    }),
  );

  return Response.json(
    {
      items,
      next_cursor: answer.next_cursor ?? null,
      ...(answer.hidden ? { hidden: answer.hidden } : {}),
    },
    { headers: varyHeaders },
  );
}

export async function GET(request: Request): Promise<Response> {
  const json = prefersJson(request.headers.get("Accept"));
  try {
    if (!(await getViewer())) return withVary(emptyResponse(401));
    const params = new URL(request.url).searchParams;
    const namespaces = params.getAll("namespace");
    const namespace = namespaces.length === 1 ? namespaces[0] : undefined;
    if (!namespace || !liveSlug.safeParse(namespace).success)
      return withVary(emptyResponse(400));
    if (!isReleased("audit_log", await readReleasedSurfaces()))
      return withVary(emptyResponse(404));

    if (json) return await handleJson(request, namespace, params);

    const format = formats(
      (await requestLocale(request.headers)) ?? "en",
      await readFrameTimeZone(),
    );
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
      return withVary(emptyResponse(502));
    }

    const headers = new Headers(varyHeaders);
    for (const name of csvHeaders) {
      const value = upstream.headers.get(name);
      if (value !== null) headers.set(name, value);
    }
    return new Response(upstream.body, {
      status: upstream.status,
      headers,
    });
  } catch (error) {
    if (sessionRefusalAddress(host.bases, error, "/"))
      return withVary(emptyResponse(401));
    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      error.status === 403
    ) {
      return Response.json(
        { detail: error.detail ?? "" },
        { status: 403, headers: varyHeaders },
      );
    }
    return withVary(await readFailure(error, json ? ["cursor"] : undefined));
  }
}
