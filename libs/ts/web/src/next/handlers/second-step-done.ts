import { host } from "@host";
import { unstable_rethrow } from "next/navigation";
import { NextResponse } from "next/server";

import { adoptSetupLanguage } from "../../server/auth";
import { readDiscovery } from "../../server/discovery";
import { clearFreshChallenge } from "../../server/fresh-challenge";
import { gate, withEndedNotice } from "../../server/gate";
import { languageCookie } from "../../server/locale";
import { cookieChange } from "../../server/session-cookie";
import { signInLanguages } from "../../server/sign-in-languages";
import { entryAddress } from "../auth/account-entry";
import {
  readCookies,
  returnPath,
  signedInAddress,
  signInAddress,
} from "../auth/auth-action";
import { privateHeaders, readFailure } from "./response";

export async function GET(request: Request): Promise<Response> {
  try {
    const supplied = new URL(request.url).searchParams.get("next");
    const next = supplied === returnPath(supplied) ? supplied : undefined;
    const access = await gate("second_step");
    if (access.kind === "notice" || !access.viewer) {
      const target =
        access.kind === "notice"
          ? new URL(entryAddress("second_step", next))
          : await withEndedNotice(signInAddress(next));
      const response = NextResponse.redirect(target, { status: 303 });
      response.headers.set("Location", target.href);
      response.headers.set("Cache-Control", privateHeaders["Cache-Control"]);
      return response;
    }
    if (!(await readDiscovery()).capabilities.account.includes("second_step"))
      return new NextResponse(null, { status: 404, headers: privateHeaders });
    const step = await host.auth.resumeSecondStep();
    const target =
      step === "next"
        ? await signedInAddress(next)
        : new URL(entryAddress("second_step", next));
    const response = NextResponse.redirect(target, { status: 303 });
    if (step === "next") {
      const session = await host.session.read(await readCookies());
      const keepLanguage = await adoptSetupLanguage(
        session.kind === "signed_in" ? session.accessToken : undefined,
        await signInLanguages(),
      );
      response.cookies.set(clearFreshChallenge());
      if (!keepLanguage)
        response.cookies.set(cookieChange(languageCookie, "", 0));
    }
    response.headers.set("Location", target.href);
    response.headers.set("Cache-Control", privateHeaders["Cache-Control"]);
    return response;
  } catch (error) {
    unstable_rethrow(error);
    return readFailure(error);
  }
}
