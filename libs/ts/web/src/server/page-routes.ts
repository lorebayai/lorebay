import "server-only";

import { redirect } from "next/navigation";
import { host } from "@host";
import { cache } from "react";
import { createPageRoutes } from "../routes";
import { withPageQuery } from "../routes/web-address";

export const readPageRoutes = cache(() => createPageRoutes(host.routes, {}));

export function redirectWithPageQuery(
  base: string,
  destination: string,
  incoming: string | URLSearchParams,
  consumed?: readonly string[],
): never {
  const query =
    typeof incoming === "string"
      ? new URL(incoming, base).searchParams
      : incoming;
  redirect(withPageQuery(base, destination, query, consumed));
}
