import {
  outlineFields,
  outlineReaderHeader,
  readTaskOutline,
} from "../../api/outlines";
import { call, WebApiError } from "../../server/caller";
import { browserRead } from "./browser-read";
import { taskQuery } from "./task-query";

const scope = taskQuery.omit({ cursor: true });

/** An open scene cannot apply reads made after a different account signs in. */
export function checkOutlineReader(request: Request, reader: string): void {
  const expected = request.headers.get(outlineReaderHeader);
  if (expected !== null && expected !== reader)
    throw new WebApiError(401, "auth.unauthorized", "problem");
}

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    scope,
    (query, reader) => {
      checkOutlineReader(request, reader);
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
