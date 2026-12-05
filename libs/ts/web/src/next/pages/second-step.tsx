import { notFound, redirect } from "next/navigation";

import { host } from "@host";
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

export default withAuthPageRetry(async function SecondStepPage() {
  const access = await gate("second_step");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === returnPath(supplied) ? supplied : undefined;
  if (!access.viewer) redirect(signInAddress(next ?? path).href);
  if (!(await readDiscovery()).capabilities.account.includes("second_step"))
    notFound();
  const state = await host.auth.readSecondStep();
  const method =
    singleQuery(url.searchParams, "view") === "backup"
      ? "backup"
      : "authenticator";
  const methodUrl = new URL(entryAddress("second_step", next));
  if (method === "authenticator") methodUrl.searchParams.set("view", "backup");
  return (
    <SecondStepClient
      action={secondStepAction.bind(null, next)}
      method={method}
      methodHref={methodUrl.href}
      backHref={releasedEntryAddress(
        "sign_in",
        await readReleasedSurfaces(),
        next,
      )}
      nextHref={returnAddress(next).href}
      waiting={state.waitingForAuthenticator}
      backupCodesLeft={state.backupCodesLeft}
      codeRules={state.codeRules}
    />
  );
});
