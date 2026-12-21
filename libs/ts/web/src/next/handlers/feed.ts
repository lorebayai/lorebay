import { z } from "zod";

import { getCardStates } from "../../api/catch-up";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { feedFilters, readEarlier, readUnseen } from "../pages/feed-data";
import { browserRead } from "./browser-read";

const query = feedFilters
  .extend({
    namespace: liveSlug,
    activity: z.literal("1").optional(),
    mode: z.enum(["earlier", "more", "card_states"]),
    cursor: z.string().min(1).optional(),
    cards: z
      .string()
      .transform((value) => value.split(","))
      .pipe(z.array(z.uuid()).min(1).max(100))
      .optional(),
  })
  .strict()
  .refine(
    ({ activity, space, mode, cards, cursor }) =>
      (!activity || Boolean(space)) &&
      (mode === "card_states"
        ? Boolean(cards) && !cursor
        : !cards && Boolean(cursor)),
  );

export function GET(request: Request) {
  const activity = new URL(request.url).searchParams.has("activity");
  return browserRead(
    request,
    query,
    async ({ mode, cards, cursor, namespace, space, agent, person, kind }) => {
      const input = { namespace, space, agent, person, kind };
      if (mode === "card_states" && cards)
        return (
          await call(getCardStates, {
            namespace: input.namespace,
            cards,
            mutes: "apply",
          })
        ).items;
      if (mode === "more") return readUnseen(input, 25, cursor);
      const page = await readEarlier(input, cursor);
      return { items: page.items, cursor: page.next_cursor };
    },
    activity ? "activity" : "feed",
  );
}
