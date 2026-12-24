import { host } from "@host";
import { getTranslations } from "next-intl/server";
import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import {
  personalFrameMode,
  spaceModeEntries,
  visibleModeEntries,
} from "../../server/frame-counts";
import { requestLocale } from "../../server/request-locale";
import { sessionRefusalAddress } from "../../server/session";
import { readSpace } from "../../server/space";
import { routeIsVisible } from "../../shell/route-navigation";
import { overviewSourceNames, overviewWidgets } from "../../widgets";
import { readOverviewSource } from "../pages/overview-data";
import { browserRead } from "./browser-read";
import { emptyResponse } from "./response";

const query = z.strictObject({
  // TODO(#1525): pass the namespace's ID once `?namespace=` takes one.
  namespace: liveSlug,
  space: z.uuid(),
  source: z.enum(overviewSourceNames),
});

export function GET(request: Request) {
  return browserRead(
    request,
    query,
    async ({ namespace, space, source }, userId) => {
      try {
        const [found, discovery, released, locale, t] = await Promise.all([
          call(getNamespace, { namespace }),
          readDiscovery(),
          readReleasedSurfaces(),
          requestLocale(request.headers),
          getTranslations(),
        ]);
        const reader = { ...found, permissions: new Set(found.permissions) };
        const served = Object.values(overviewWidgets).some(
          (widget) =>
            widget.sources.includes(source) &&
            isReleased(widget.surface, released),
        );
        if (!served || !reader.permissions.has("read_content"))
          return emptyResponse(404);
        const record = await readSpace(namespace, space);
        // As the page does: space pages released, and the host's limit for this very space.
        const language = locale ?? "en";
        const restrictedTo = spaceModeEntries(
          discovery,
          { namespace: reader, space: record, released, locale: language },
          visibleModeEntries(personalFrameMode(discovery, reader, language)),
        );
        if (!routeIsVisible({ released, restrictedTo }, "space"))
          return emptyResponse(404);
        return await readOverviewSource(source, {
          namespace: found.slug,
          namespaceId: found.id,
          userId,
          personId: found.person_id ?? userId,
          space: { id: record.id, slug: record.slug, name: record.name },
          locale: language,
          webBase: host.bases.web,
          nowMs: Date.now(),
          t,
        });
      } catch (error) {
        // A 401 makes the browser reread the page, whose own reads lead to sign-in.
        if (sessionRefusalAddress(host.bases, error, "/"))
          return emptyResponse(401);
        throw error;
      }
    },
    "overview",
  );
}
