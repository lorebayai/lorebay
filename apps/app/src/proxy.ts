import { createProxy } from "@lorebay/web/server";

import { host } from "./host";

export const proxy = createProxy(host);

export const config = {
  matcher: ["/((?!_next/static|_next/image|favicon\\.ico$|email/).*)"],
};
