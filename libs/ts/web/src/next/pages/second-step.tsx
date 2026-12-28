import { notFound, redirect } from "next/navigation";

import { host } from "@host";
import { getLocale } from "next-intl/server";

import { WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { gate, withEndedNotice } from "../../server/gate";
import {
  answeredWithBackupCodes,
  secondStepAction,
} from "../actions/second-step";
import { entryAddress, releasedEntryAddress } from "../auth/account-entry";
import {
  returnAddress,
  returnPath,
  signedInAddress,
  signInAddress,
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
import { SecondStepClient } from "./second-step-client";

export const generateMetadata = authPageMetadata("sign_in_second_step");

const Page = withAuthPageRetry(async function SecondStepPage() {
  const access = await gate("second_step");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === returnPath(supplied) ? supplied : undefined;
  if (!access.viewer)
    redirect((await withEndedNotice(signInAddress(next ?? path))).href);
  if (!(await readDiscovery()).capabilities.account.includes("second_step"))
    notFound();
  const step = await host.auth.resumeSecondStep();
  // Only a passed session can read the profile that decides where it goes.
  const onward =
    step === "next" ? await signedInAddress(next) : returnAddress(next);
  // A finished setup renders here with its backup codes, which a redirect would lose.
  if (step === "next" && !(await answeredWithBackupCodes())) {
    const done = new URL(`${entryAddress("second_step")}/done`);
    if (next !== undefined) done.searchParams.set("next", next);
    redirect(done.href);
  }
  if (step === "setup") {
    try {
      // The setup's own read: a session no longer admitted to it loads again and resumes.
      await host.auth.readSecondStep();
    } catch (error) {
      if (
        error instanceof WebApiError &&
        error.code === "session.second_step_required"
      )
        redirect(entryAddress("second_step", next));
      throw error;
    }
  }
  const view = step === "code" ? "code" : "setup";
  const method =
    singleQuery(url.searchParams, "view") === "backup"
      ? "backup"
      : "authenticator";
  const methodUrl = new URL(entryAddress("second_step", next));
  if (method === "authenticator") methodUrl.searchParams.set("view", "backup");
  const { userId } = access.viewer;
  const signInBack = releasedEntryAddress(
    "sign_in",
    await readReleasedSurfaces(),
    next,
  );
  const backHref =
    signInBack && `${signInBack}${signInBack.includes("?") ? "&" : "?"}fresh=1`;
  return (
    <SignedOutLanguage show>
      <SecondStepClient
        key={`${userId}:${view}`}
        webBase={host.bases.web}
        userId={userId}
        returnPath={next ?? path}
        step={view}
        action={secondStepAction.bind(null, userId, next)}
        method={method}
        methodHref={methodUrl.href}
        backHref={backHref}
        nextHref={onward.href}
        codeRules={host.secondStepCodeRules?.(await getLocale())}
      />
    </SignedOutLanguage>
  );
});

export default withAreas(["account"], Page);
