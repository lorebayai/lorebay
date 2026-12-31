import { host } from "@host";
import { cookies } from "next/headers";
import type { z } from "zod";

import type { Discovery, Surface } from "../../api/discovery";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { languageHeader } from "../../server/address";
import { getConfig } from "../../server/config";
import { readDiscovery } from "../../server/discovery";
import { offeredLocales } from "../../server/locale";
import { withRequest } from "../../server/request-scope";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

type ReadSurfaces = Surface | readonly Surface[];

async function withDiscoveryLocale<T>(
  headers: Headers,
  discovery: Discovery,
  read: () => Promise<T>,
) {
  if (headers.has(languageHeader)) return read();
  const locales = offeredLocales(host.locales, getConfig().localeFixture);
  const preferred = discovery.default_language;
  const localized = new Headers(headers);
  localized.set(
    languageHeader,
    preferred && locales.includes(preferred) ? preferred : "en",
  );
  const values = Object.fromEntries(
    (await cookies()).getAll().map(({ name, value }) => [name, value]),
  );
  return withRequest({ headers: localized, cookies: values }, read);
}

/** Answers a signed-in browser's read of a surfaced space route, refusing a repeated or invalid parameter. */
export async function browserRead<Schema extends z.ZodObject>(
  request: Request,
  schema: Schema,
  read: (
    query: z.output<Schema>,
    reader: string,
    context: { discovery: Discovery; released: ReadonlySet<string> },
  ) => Promise<unknown>,
  surface:
    ReadSurfaces | ((query: z.output<Schema>) => ReadSurfaces) = "space_pages",
  validationFields?: readonly string[],
): Promise<Response> {
  try {
    const viewer = await getViewer();
    if (!viewer) return emptyResponse(401);
    const search = new URL(request.url).searchParams;
    if (
      Object.keys(schema.shape).some((name) => search.getAll(name).length > 1)
    )
      return emptyResponse(400);
    const query = schema.safeParse(Object.fromEntries(search));
    if (!query.success) return emptyResponse(400);
    const discovery = await readDiscovery();
    const released = releasedSurfaces(discovery);
    const required =
      typeof surface === "function" ? surface(query.data) : surface;
    const available =
      typeof required === "string"
        ? isReleased(required, released)
        : required.some((entry) => isReleased(entry, released));
    if (!available) return emptyResponse(404);
    const answer = await withDiscoveryLocale(request.headers, discovery, () =>
      read(query.data, viewer.userId, { discovery, released }),
    );
    return answer instanceof Response
      ? answer
      : Response.json(answer, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error, validationFields);
  }
}
