import { host } from "@host";
import { cookies } from "next/headers";
import { NextResponse } from "next/server";

import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import { startDevice } from "../../server/device";
import {
  clearFreshChallenge,
  takeFreshChallenge,
} from "../../server/fresh-challenge";
import { languageCookie } from "../../server/locale";
import { cookieChange } from "../../server/session-cookie";
import { signInLanguages } from "../../server/sign-in-languages";
import {
  documentAddress,
  endReplacedSession,
  localAuthDestination,
  mergeCookieChanges,
  returnAddress,
  returnPath,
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
    const languages = await signInLanguages(
      snapshot[languageCookie],
      request.headers.get("accept-language"),
    );
    const { result, change } = await startDevice(() =>
      host.auth.exchangeOidcCode({
        code: params.get("code") ?? "",
        state: params.get("state") ?? "",
        cookies: snapshot,
        freshChallenge,
        ...(languages && { languages }),
        ...(error !== null ? { error } : {}),
        ...(errorDescription !== null ? { errorDescription } : {}),
      }),
    );

    if (result.kind === "refused") {
      const signIn = webAddress(host.bases, routePath("sign_in"));
      if (
        result.code === "session.fresh_sign_in_required" ||
        result.reauthenticate
      ) {
        signIn.searchParams.set("fresh", "1");
      }
      signIn.searchParams.set("notice", result.code);
      if (result.next !== undefined) {
        signIn.searchParams.set("next", returnPath(result.next));
      }
      const response = NextResponse.redirect(signIn, { status: 303 });
      for (const [name, value] of Object.entries(result.changes?.headers ?? {}))
        response.headers.set(name, value);
      for (const cookie of result.changes?.cookies ?? [])
        response.cookies.set(cookie);
      response.headers.set("Location", signIn.href);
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
    const finishesSignIn =
      result.kind === "signed_in" ||
      (setsSession(result) && result.page !== "second_step");
    if (result.kind === "signed_in")
      response.cookies.set(clearFreshChallenge());
    if (finishesSignIn)
      response.cookies.set(cookieChange(languageCookie, "", 0));
    response.headers.set("Location", target.href);
    response.headers.set("Cache-Control", privateHeaders["Cache-Control"]);
    return response;
  } catch (error) {
    return readFailure(error);
  }
}
