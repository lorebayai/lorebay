import { host } from "@host";
import { getTranslations } from "next-intl/server";
import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { sessionRefusalAddress } from "../../server/session";
import { readSpace } from "../../server/space";
import { readPins } from "../pages/overview-data";
import { browserRead } from "./browser-read";
import { emptyResponse } from "./response";

const query = z.strictObject({
  namespace: liveSlug,
  space: z.uuid(),
});

export function GET(request: Request) {
  return browserRead(
    request,
    query,
    async ({ namespace, space }) => {
      try {
        const [found, released, t] = await Promise.all([
          call(getNamespace, { namespace }),
          readReleasedSurfaces(),
          getTranslations(),
        ]);
        const reader = { ...found, permissions: new Set(found.permissions) };
        if (
          !isReleased("files_page", released) ||
          !reader.permissions.has("read_content")
        )
          return emptyResponse(404);
        const record = await readSpace(namespace, space);
        return await readPins(
          {
            namespace: found.slug,
            namespaceId: found.id,
            space: { id: record.id, slug: record.slug, name: record.name },
            webBase: host.bases.web,
            t,
          },
          ["file", "link"],
        );
      } catch (error) {
        if (sessionRefusalAddress(host.bases, error, "/"))
          return emptyResponse(401);
        throw error;
      }
    },
    "pins",
  );
}
