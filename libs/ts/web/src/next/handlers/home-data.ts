import { host } from "@host";
import { getTranslations } from "next-intl/server";
import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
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
  const source = new URL(request.url).searchParams.get("source");
  return browserRead(
    request,
    query,
    async ({ namespace, source, goals }, userId) => {
      try {
        const [found, released, timeZone, t] = await Promise.all([
          call(getNamespace, { namespace }),
          readReleasedSurfaces(),
          readFrameTimeZone(),
          getTranslations(),
        ]);
        const context = homeContext({
          namespace: found,
          userId,
          released,
          timeZone,
          t,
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
    // The asked source's surface; the query above refuses an unknown source first.
    Object.values(homeWidgets).find((widget) => widget.source === source)
      ?.surface ?? "home",
  );
}
