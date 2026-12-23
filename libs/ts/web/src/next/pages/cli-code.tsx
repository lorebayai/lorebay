import { redirect } from "next/navigation";

import { getDeviceRequest, getProfile } from "../../api/accounts";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { readDiscovery } from "../../server/discovery";
import { call, WebApiError } from "../../server/caller";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { decideCliCodeAction } from "../actions/cli-code";
import { entryAddress } from "../auth/account-entry";
import { opaqueCode, refused, signInAddress } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { CliCodeClient, CliCodeLapsed } from "./cli-code-client";

export { generateMetadata } from "../auth/auth-page";

const codeInput = getDeviceRequest.input.extend({ user_code: opaqueCode });

export default withAuthPageRetry(async function CliCodePage() {
  const access = await gate("cli_code");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  if (!access.viewer) redirect(signInAddress(path).href);
  const code = singleQuery(url.searchParams, "code");
  if (code === undefined && !url.searchParams.has("code"))
    return <CliCodeClient entryHref={entryAddress("cli_code")} />;

  const input = codeInput.safeParse({ user_code: code });
  if (!input.success) return <CliCodeLapsed />;
  let request;
  let profile;
  try {
    request = await call(getDeviceRequest, input.data);
    if (isReleased("profile", releasedSurfaces(await readDiscovery())))
      profile = await call(getProfile, {});
  } catch (error) {
    endSessionOnRefusal(error, path);
    if (error instanceof WebApiError && error.code === "not_found.generic")
      return <CliCodeLapsed />;
    if (error instanceof WebApiError && error.code === "sign_in.locked")
      return (
        <CliCodeClient
          entryHref={entryAddress("cli_code")}
          locked={refused(error)}
        />
      );
    throw error;
  }

  const namespaces = "namespaces" in request ? request.namespaces : [];
  return (
    <CliCodeClient
      code={input.data.user_code}
      device={request.device_name}
      email={profile?.email ?? undefined}
      expires={request.expires_at}
      step={"step" in request ? request.step : undefined}
      namespaces={namespaces.map(({ slug, name }) => ({
        id: slug,
        name,
      }))}
      action={decideCliCodeAction.bind(
        null,
        input.data.user_code,
        path,
        namespaces.map(({ slug }) => slug),
      )}
    />
  );
});
