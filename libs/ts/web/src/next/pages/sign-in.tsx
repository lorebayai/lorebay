import { host } from "@host";
import { headers } from "next/headers";
import { redirect } from "next/navigation";
import { getLocale } from "next-intl/server";

import { releasedSurfaces, signUpOffered } from "../../capabilities";
import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import {
  appearanceHeader,
  type AppearanceSnapshot,
} from "../../server/appearance";
import { WebApiError } from "../../server/caller";
import { configuredLocales } from "../../server/configured-locales";
import { readAccountDiscovery, readDiscovery } from "../../server/discovery";
import { gate, getAcceptedViewer } from "../../server/gate";
import { refusesSignIn, type Viewer } from "../../server/session";
import { freshSignInSteps } from "../../shell/fresh-sign-in-steps";
import { slotContext } from "../../slots";
import { signInAction } from "../actions/sign-in";
import {
  challengeDelivery,
  documentBotCheck,
  emailSignInOnly,
  entryMethods,
  recoveryOffered,
  releasedEntryAddress,
  signUpDrawn,
} from "../auth/account-entry";
import {
  isDownloadAddress,
  isExportDownloadAddress,
  returnAddress,
  returnPath,
} from "../auth/auth-action";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignedOutLanguage } from "../auth/signed-out-language";
import { withAreas } from "../messages";
import { SignInClient } from "./sign-in-client";

export const generateMetadata = authPageMetadata("sign_in");

function askedStep(query: URLSearchParams) {
  const asked = singleQuery(query, "for");
  return freshSignInSteps.find((step) => step === asked);
}

/** The page a fresh sign-in came from, without the step held there. */
function pageBefore(next: string | undefined): string | undefined {
  if (next === undefined) return;
  const address = returnAddress(next);
  // A download address is the refused step itself, not a page to go back to.
  if (isDownloadAddress(address)) return;
  // The code page asks for the sign-in again while it holds a code.
  const codePage = webAddress(host.bases, routePath("cli_code"));
  if (address.pathname === codePage.pathname)
    address.searchParams.delete("code");
  address.searchParams.delete("resume");
  return address.href;
}

async function showsLanguagePicker(viewer: Viewer | null): Promise<boolean> {
  if (configuredLocales().length < 2) return false;
  if (!viewer) return true;
  const header = (await headers()).get(appearanceHeader);
  if (header) {
    const snapshot = JSON.parse(
      decodeURIComponent(header),
    ) as AppearanceSnapshot;
    if (snapshot.viewerId === viewer.userId) {
      if ("appearance" in snapshot) return false;
      const { status, code, kind } = snapshot.refusal;
      return refusesSignIn(new WebApiError(status, code, kind));
    }
  }
  try {
    return !(await getAcceptedViewer());
  } catch {
    return false;
  }
}

const Page = withAuthPageRetry(async function SignInPage() {
  const access = await gate("sign_in");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { url } = await authRequest();
  const discovery = await readAccountDiscovery();
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === undefined ? undefined : returnPath(supplied);
  const fresh = singleQuery(url.searchParams, "fresh") === "1";
  const notice = singleQuery(url.searchParams, "notice");
  if (
    !fresh &&
    (!notice || notice === "session.ended" || notice.startsWith("password.")) &&
    access.viewer &&
    (await getAcceptedViewer())
  ) {
    const target = returnAddress(next);
    redirect(
      target.pathname === url.pathname
        ? returnAddress(undefined).href
        : target.href,
    );
  }
  const { methods, providers } = entryMethods(discovery);
  const released = releasedSurfaces(discovery);
  const { bot_check: config } = discovery.capabilities;
  const botCheck = await documentBotCheck(methods.password ? config : null);
  const step = askedStep(url.searchParams);
  const rawSignInHref = releasedEntryAddress("sign_in", released, next);
  const signInHref = (() => {
    if (!rawSignInHref || !fresh) return rawSignInHref;
    const target = new URL(rawSignInHref);
    target.searchParams.set("fresh", "1");
    if (step) target.searchParams.set("for", step);
    return target.href;
  })();
  return (
    <SignedOutLanguage show={await showsLanguagePicker(access.viewer)}>
      <SignInClient
        action={signInAction.bind(null, next, fresh)}
        entry={{ returnTo: next }}
        forExport={
          next !== undefined && isExportDownloadAddress(returnAddress(next))
            ? "download"
            : undefined
        }
        fresh={fresh}
        step={step}
        backHref={fresh ? pageBefore(next) : undefined}
        signInHref={signInHref}
        methods={methods}
        emailOnly={emailSignInOnly(discovery)}
        providers={providers}
        newAccountNotice={
          !fresh && providers.length
            ? host.slots.newAccountNotice?.(
                slotContext(
                  await readDiscovery(),
                  null,
                  null,
                  await getLocale(),
                ),
              )
            : undefined
        }
        notice={notice}
        botCheck={botCheck}
        delivery={botCheck ? await challengeDelivery() : undefined}
        signUpHref={
          !fresh &&
          signUpOffered(discovery, false) &&
          signUpDrawn(discovery, false)
            ? releasedEntryAddress("sign_up", released, next)
            : undefined
        }
        recoveryHref={
          recoveryOffered(discovery)
            ? releasedEntryAddress("forgot_password", released, next)
            : undefined
        }
      />
    </SignedOutLanguage>
  );
});

export default withAreas(["account"], Page);
