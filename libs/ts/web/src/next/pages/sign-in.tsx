import { host } from "@host";
import { getLocale } from "next-intl/server";

import { releasedSurfaces, signUpOffered } from "../../capabilities";
import { readAccountDiscovery, readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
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

function exportAsking(
  query: URLSearchParams,
  next: string | undefined,
): "again" | "download" | undefined {
  if (
    singleQuery(query, "fresh") === "1" &&
    singleQuery(query, "for") === "export"
  )
    return "again";
  if (next !== undefined && isExportDownloadAddress(returnAddress(next)))
    return "download";
}

const Page = withAuthPageRetry(async function SignInPage() {
  const access = await gate("sign_in");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { url } = await authRequest();
  const discovery = await readAccountDiscovery();
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === undefined ? undefined : returnPath(supplied);
  const fresh = singleQuery(url.searchParams, "fresh") === "1";
  const { methods, providers } = entryMethods(discovery);
  const released = releasedSurfaces(discovery);
  const { bot_check: config } = discovery.capabilities;
  const botCheck = await documentBotCheck(methods.password ? config : null);
  return (
    <SignedOutLanguage show={!access.viewer}>
      <SignInClient
        action={signInAction.bind(null, next, fresh)}
        entry={{ returnTo: next }}
        forExport={exportAsking(url.searchParams, next)}
        fresh={fresh}
        methods={methods}
        emailOnly={emailSignInOnly(discovery)}
        providers={providers}
        newAccountNotice={
          providers.length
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
        notice={singleQuery(url.searchParams, "notice")}
        botCheck={botCheck}
        delivery={botCheck ? await challengeDelivery() : undefined}
        signUpHref={
          signUpOffered(discovery, false) && signUpDrawn(discovery, false)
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
