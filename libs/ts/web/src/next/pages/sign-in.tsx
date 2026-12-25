import { host } from "@host";
import type { Metadata } from "next";
import { getTranslations } from "next-intl/server";

import { releasedSurfaces, signUpOffered } from "../../capabilities";
import { webAddress } from "../../server/address";
import { readAccountDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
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
import { returnAddress, returnPath } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { withAreas } from "../messages";
import { SignInClient } from "./sign-in-client";

export async function generateMetadata(): Promise<Metadata> {
  const t = await getTranslations();
  return { title: t("web.shell.pageNames.sign_in"), referrer: "strict-origin" };
}

function exportAsking(
  query: URLSearchParams,
  next: string | undefined,
): "again" | "download" | undefined {
  if (
    singleQuery(query, "fresh") === "1" &&
    singleQuery(query, "for") === "export"
  )
    return "again";
  const downloads = webAddress(host.bases, "/web/exports/").pathname;
  if (next !== undefined && returnAddress(next).pathname.startsWith(downloads))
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
    <SignInClient
      action={signInAction.bind(null, next, fresh)}
      entry={{ returnTo: next }}
      forExport={exportAsking(url.searchParams, next)}
      fresh={fresh}
      methods={methods}
      emailOnly={emailSignInOnly(discovery)}
      providers={providers}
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
  );
});

export default withAreas(["account"], Page);
