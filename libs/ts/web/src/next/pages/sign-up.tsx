import { host } from "@host";
import type { Metadata } from "next";
import { getLocale, getTranslations } from "next-intl/server";

import { releasedSurfaces, signUpOffered } from "../../capabilities";
import { readAccountDiscovery, readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import type { SetupLinkContext } from "../../server/auth";
import { slotContext } from "../../slots";
import { passwordRule } from "../../views/account/accounts/sign-up/account-validation";
import { signUpAction } from "../actions/sign-up";
import {
  challengeDelivery,
  documentBotCheck,
  emailSignUpOffered,
  entryMethods,
  releasedEntryAddress,
  signUpDrawn,
} from "../auth/account-entry";
import { returnPath } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { withAreas } from "../messages";
import { SignUpClient } from "./sign-up-client";

export async function generateMetadata(): Promise<Metadata> {
  const t = await getTranslations();
  return { title: t("web.shell.pageNames.sign_up"), referrer: "strict-origin" };
}

export async function SignUpPageContent({
  setup,
  entry,
}: {
  setup?: SetupLinkContext;
  entry?: { org: string; namesAddress: boolean };
}) {
  const { url } = await authRequest();
  const discovery = await readAccountDiscovery();
  const { methods, providers } = entryMethods(discovery);
  const {
    sign_up: policy,
    flow_modes: modes,
    bot_check: config,
  } = discovery.capabilities;
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === undefined ? undefined : returnPath(supplied);
  const released = releasedSurfaces(discovery);
  const hosted = modes.sign_up === "hosted";
  const signUp = policy ?? "closed";
  const emailSignUp = emailSignUpOffered(discovery);
  const offered = {
    ...methods,
    password: emailSignUp,
    emailLink: emailSignUp && !setup && methods.emailLink,
  };
  const choices = setup ? [] : providers;
  if (
    signUpOffered(discovery, Boolean(setup)) &&
    !signUpDrawn(discovery, Boolean(setup))
  )
    return <AuthLinkNotice access={{ address: url.href }} />;
  const botCheck = await documentBotCheck(
    signUpOffered(discovery, Boolean(setup)) ? config : null,
  );
  const notice = host.slots.signUpNotice?.(
    slotContext(await readDiscovery(), null, null, await getLocale()),
  );
  return (
    <SignUpClient
      action={signUpAction.bind(null, next, setup)}
      entry={{ returnTo: next }}
      signUp={signUp}
      setupLink={entry}
      hosted={hosted}
      passwordRule={hosted ? undefined : passwordRule}
      providers={choices}
      methods={offered}
      delivery={botCheck ? await challengeDelivery() : undefined}
      botCheck={botCheck}
      signInHref={releasedEntryAddress("sign_in", released, next)}
      signUpNotice={notice}
    />
  );
}

const Page = withAuthPageRetry(async function SignUpPage() {
  const access = await gate("sign_up");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  return SignUpPageContent({});
});

export default withAreas(["account"], Page);
