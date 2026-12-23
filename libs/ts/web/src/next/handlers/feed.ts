import { z } from "zod";

import { liveSlug } from "../../live/scope";
import {
  feedFilters,
  readActors,
  readEarlier,
  readRetained,
  readUnseen,
} from "../pages/feed-data";
import { browserRead } from "./browser-read";

const cardIds = z
  .string()
  .transform((value) => value.split(","))
  .pipe(z.array(z.uuid()).min(1).max(100))
  .optional();
const query = feedFilters
  .extend({
    namespace: liveSlug,
    activity: z.literal("1").optional(),
    mode: z.enum(["actors", "earlier", "more", "card_states"]),
    cursor: z.string().min(1).optional(),
    cards: cardIds,
    seen: z.literal("1").optional(),
  })
  .strict()
  .refine(
    ({ activity, space, mode, cards, cursor, seen }) =>
      (!activity || Boolean(space)) &&
      (mode === "card_states"
        ? Boolean(cards) && !cursor
        : !cards &&
          (mode === "actors"
            ? !cursor && !seen
            : Boolean(cursor) &&
              (mode === "earlier" || Boolean(activity && !seen)))),
  );

export function GET(request: Request) {
  const activity = new URL(request.url).searchParams.has("activity");
  return browserRead(
    request,
    query,
    async ({
      mode,
      cards,
      cursor,
      seen,
      namespace,
      space,
      agent,
      person,
      kind,
    }) => {
      const scope = { namespace, space, agent, person, kind };
      if (mode === "actors")
        return { actors: await readActors(namespace, space) };
      if (mode === "card_states" && cards)
        return readRetained(scope, cards, Boolean(seen));
      if (!cursor) throw new Error("Missing feed cursor");
      if (mode === "more") {
        const {
          items,
          asOf,
          cursor: next,
        } = await readUnseen(scope, 25, cursor);
        return { items, asOf, cursor: next };
      }
      return readEarlier(scope, cursor, Boolean(seen));
    },
    activity ? "activity" : "feed",
  );
}
