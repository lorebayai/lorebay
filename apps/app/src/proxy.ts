import { createProxy } from "@lorebay/web/server";

import { host } from "./host";

export const proxy = createProxy(host);

export const config = {
  // Static files skip the proxy, which reads the session and may refresh it.
  matcher: [
    "/((?!_next/static|_next/image|favicon\\.ico$|icon\\.svg$|apple-icon\\.png$|email/).*)",
  ],
};
