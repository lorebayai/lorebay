import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { modeShows } from "../../server/frame-counts";
import { requestLocale } from "../../server/request-locale";
import { sessionRefusalAddress } from "../../server/session";
import { homeSourceNames, homeWidgets } from "../../widgets";
import { homeContext, readHomeSource } from "../pages/home-data";
import { browserRead } from "./browser-read";
import { emptyResponse } from "./response";

const query = z.strictObject({
  // TODO(#1525): pass the namespace's ID once `?namespace=` takes one.
  namespace: liveSlug,
  source: z.enum(homeSourceNames),
  goals: z.literal("all").optional(),
});

export function GET(request: Request) {
  return browserRead(
    request,
    query,
    async ({ namespace, source, goals }, userId) => {
      try {
        const [found, discovery, released, locale, timeZone, t] =
          await Promise.all([
            call(getNamespace, { namespace }),
            readDiscovery(),
            readReleasedSurfaces(),
            requestLocale(request.headers),
            readFrameTimeZone(),
            getTranslations(),
          ]);
        // The part's own surface has to be released too, and the person's mode has to show Home.
        const served = Object.values(homeWidgets).some(
          (widget) =>
            widget.source === source && isReleased(widget.surface, released),
        );
        if (!served || !modeShows(discovery, found, locale, "home"))
          return emptyResponse(404);
        const context = homeContext({
          namespace: found,
          userId,
          released,
          timeZone,
          t,
          locale: await getLocale(),
          allGoals: goals === "all",
        });
        return await readHomeSource(source, context);
      } catch (error) {
        // A 401 makes the browser reread the page, whose own reads lead to sign-in.
        if (sessionRefusalAddress(host.bases, error, "/"))
          return emptyResponse(401);
        throw error;
      }
    },
    "home",
  );
}
