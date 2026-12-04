import { host } from "@host";
import { cookies } from "next/headers";
import { NextResponse } from "next/server";

import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import { startDevice } from "../../server/device";
import { safeNext } from "../../server/safe-next";
import { privateHeaders, readFailure } from "./response";

function callbackAddress(address: string): URL {
  const base = new URL(host.bases.web);
  const target = new URL(address, base);
  const prefix = base.pathname.replace(/\/+$/u, "");
  if (
    address.startsWith("/") &&
    !address.startsWith("//") &&
    target.pathname !== prefix &&
    !target.pathname.startsWith(prefix + "/")
  ) {
    target.pathname = prefix + target.pathname;
  }
  return target;
}

export async function GET(request: Request): Promise<Response> {
  try {
    const params = new URL(request.url).searchParams;
    const incoming = await cookies();
    const { result, change } = await startDevice(() =>
      host.auth.exchangeOidcCode({
        code: params.get("code") ?? "",
        state: params.get("state") ?? "",
        cookies: Object.fromEntries(
          incoming.getAll().map(({ name, value }) => [name, value]),
        ),
      }),
    );

    if (result.kind === "refused") {
      const signIn = webAddress(host.bases, routePath("sign_in"));
      signIn.searchParams.set("notice", result.code);
      return NextResponse.redirect(signIn, {
        status: 303,
        headers: privateHeaders,
      });
    }

    const next =
      result.kind === "signed_in"
        ? safeNext(result.next, host.bases.web)
        : result.address;
    const target = callbackAddress(next);
    const response = NextResponse.redirect(target, { status: 303 });
    for (const [name, value] of Object.entries(result.changes?.headers ?? {}))
      response.headers.set(name, value);
    for (const cookie of result.changes?.cookies ?? [])
      response.cookies.set(cookie);
    if (change) response.cookies.set(change);
    response.headers.set("Location", target.href);
    response.headers.set("Cache-Control", privateHeaders["Cache-Control"]);
    return response;
  } catch (error) {
    return readFailure(error);
  }
}
