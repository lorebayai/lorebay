import { host } from "@host";
import { cookies } from "next/headers";
import { NextResponse } from "next/server";

import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import { startDevice } from "../../server/device";
import {
  clearFreshChallenge,
  clearFreshReturn,
  takeFreshChallenge,
  takeFreshReturn,
} from "../../server/fresh-challenge";
import {
  documentAddress,
  endReplacedSession,
  localAuthDestination,
  mergeCookieChanges,
  returnAddress,
  setsSession,
  signedInAddress,
} from "../auth/auth-action";
import { privateHeaders, readFailure } from "./response";

export async function GET(request: Request): Promise<Response> {
  try {
    const params = new URL(request.url).searchParams;
    const incoming = await cookies();
    const snapshot = Object.fromEntries(
      incoming.getAll().map(({ name, value }) => [name, value]),
    );
    const error = params.get("error");
    const errorDescription = params.get("error_description");
    const freshChallenge = takeFreshChallenge(snapshot);
    const freshReturn = takeFreshReturn(snapshot);
    const { result, change } = await startDevice(() =>
      host.auth.exchangeOidcCode({
        code: params.get("code") ?? "",
        state: params.get("state") ?? "",
        cookies: snapshot,
        freshChallenge,
        ...(error !== null ? { error } : {}),
        ...(errorDescription !== null ? { errorDescription } : {}),
      }),
    );

    if (result.kind === "refused") {
      let target: URL;
      let clearFresh = false;
      if (freshReturn && error === "access_denied") {
        target = webAddress(
          host.bases,
          routePath("request_link", { token: freshReturn }),
        );
        target.searchParams.set("sign_in", "unfinished");
        clearFresh = true;
      } else if (
        freshReturn &&
        (result.code === "session.fresh_sign_in_required" ||
          (freshChallenge !== undefined && result.code === "session.ended"))
      ) {
        target = webAddress(
          host.bases,
          routePath("request_link", { token: freshReturn }),
        );
        target.searchParams.set("sign_in", "cant_approve");
        clearFresh = true;
      } else {
        target = webAddress(host.bases, routePath("sign_in"));
        if (result.code === "session.fresh_sign_in_required")
          target.searchParams.set("fresh", "1");
        target.searchParams.set("notice", result.code);
        if (freshReturn) {
          target.searchParams.set(
            "next",
            routePath("request_link", { token: freshReturn }),
          );
        }
      }
      const response = NextResponse.redirect(target, { status: 303 });
      for (const [name, value] of Object.entries(result.changes?.headers ?? {}))
        response.headers.set(name, value);
      for (const cookie of result.changes?.cookies ?? [])
        response.cookies.set(cookie);
      if (clearFresh) {
        response.cookies.set(clearFreshChallenge());
        response.cookies.set(clearFreshReturn());
      }
      response.headers.set("Location", target.href);
      response.headers.set("Cache-Control", privateHeaders["Cache-Control"]);
      return response;
    }

    const replaced = setsSession(result)
      ? await endReplacedSession(snapshot)
      : undefined;

    const written = mergeCookieChanges(replaced, result.changes, change);
    const continuation =
      result.kind === "next_page" &&
      (result.page === "hosted" || result.page === "oidc");
    const external = continuation && documentAddress(result.address);
    const target = external
      ? new URL(external)
      : continuation
        ? returnAddress(undefined)
        : result.kind === "signed_in"
          ? await signedInAddress(result.next, written)
          : localAuthDestination(result);
    const response = NextResponse.redirect(target, { status: 303 });
    for (const [name, value] of Object.entries(result.changes?.headers ?? {}))
      response.headers.set(name, value);
    for (const cookie of written) response.cookies.set(cookie);
    if (result.kind === "signed_in") {
      response.cookies.set(clearFreshChallenge());
      response.cookies.set(clearFreshReturn());
    }
    response.headers.set("Location", target.href);
    response.headers.set("Cache-Control", privateHeaders["Cache-Control"]);
    return response;
  } catch (error) {
    return readFailure(error);
  }
}
