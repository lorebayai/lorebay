import { headers } from "next/headers";
import { notFound, redirect } from "next/navigation";

import { host } from "@host";
import { WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import { secondStepAction } from "../actions/second-step";
import { entryAddress, releasedEntryAddress } from "../auth/account-entry";
import { returnAddress, returnPath, signInAddress } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SecondStepClient } from "./second-step-client";

export { generateMetadata } from "../auth/auth-page";

/** Whether this render answers a form posted without script. */
async function answersFormPost() {
  const type = (await headers()).get("content-type");
  return type?.startsWith("multipart/form-data") ?? false;
}

export default withAuthPageRetry(async function SecondStepPage() {
  const access = await gate("second_step");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === returnPath(supplied) ? supplied : undefined;
  if (!access.viewer) redirect(signInAddress(next ?? path).href);
  if (!(await readDiscovery()).capabilities.account.includes("second_step"))
    notFound();
  const step = await host.auth.resumeSecondStep();
  // Without script a finished setup renders here with its backup codes, which a redirect would lose.
  if (step === "next" && !(await answersFormPost()))
    redirect(returnAddress(next).href);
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
  return (
    <SecondStepClient
      key={view}
      step={view}
      action={secondStepAction.bind(null, next)}
      method={method}
      methodHref={methodUrl.href}
      backHref={releasedEntryAddress(
        "sign_in",
        await readReleasedSurfaces(),
        next,
      )}
      nextHref={returnAddress(next).href}
      codeRules={host.secondStepCodeRules}
    />
  );
});
