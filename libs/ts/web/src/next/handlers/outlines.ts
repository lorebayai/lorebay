import { outlineFields, readTaskOutline } from "../../api/outlines";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";
import { taskQuery } from "./task-query";

const scope = taskQuery.omit({ cursor: true });

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    scope,
    (query) => {
      const search = new URL(request.url).searchParams;
      const fields = Object.fromEntries(
        outlineFields.map((field) => {
          const values = search.getAll(field);
          return [field, values.length > 1 ? values : values[0]];
        }),
      );
      return call(readTaskOutline, { ...query, ...fields });
    },
    "live_view",
    outlineFields,
  );
}
