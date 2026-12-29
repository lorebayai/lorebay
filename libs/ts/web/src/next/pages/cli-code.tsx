import { host } from "@host";
import { redirect } from "next/navigation";
import { getTranslations } from "next-intl/server";

import { getDeviceRequest, getProfile } from "../../api/accounts";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { routePath } from "../../routes";
import { readDiscovery } from "../../server/discovery";
import { call, WebApiError } from "../../server/caller";
import { gate, withEndedNotice } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { namespaceName } from "../../shell/namespace-name";
import { decideCliCodeAction } from "../actions/cli-code";
import { entryAddress } from "../auth/account-entry";
import {
  opaqueCode,
  refused,
  signInAddress,
  usernameAddress,
} from "../auth/auth-action";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { withAreas } from "../messages";
import { CliCodeClient, CliCodeLapsed, CliCodeUsed } from "./cli-code-client";

export const generateMetadata = authPageMetadata("sign_in_code");

const codeInput = getDeviceRequest.input.extend({ user_code: opaqueCode });

const Page = withAuthPageRetry(async function CliCodePage() {
  const access = await gate("cli_code");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  if (!access.viewer)
    redirect((await withEndedNotice(signInAddress(path))).href);
  const released = releasedSurfaces(await readDiscovery());
  const profile = isReleased("profile", released)
    ? await call(getProfile, {}).catch((error: unknown) => {
        endSessionOnRefusal(error, path);
        throw error;
      })
    : undefined;
  // Without `sign_in` the username page sends the person straight back here.
  if (profile && !profile.username_confirmed && isReleased("sign_in", released))
    redirect(usernameAddress(path).href);
  const code = singleQuery(url.searchParams, "code");
  if (code === undefined && !url.searchParams.has("code"))
    return <CliCodeClient entryHref={entryAddress("cli_code")} />;

  const input = codeInput.safeParse({ user_code: code });
  if (!input.success) return <CliCodeLapsed />;
  let request;
  try {
    request = await call(getDeviceRequest, input.data);
  } catch (error) {
    endSessionOnRefusal(error, path);
    if (error instanceof WebApiError && error.code === "sign_in.already_used")
      return <CliCodeUsed />;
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
  const requested = singleQuery(url.searchParams, "namespace");
  const initialNamespace =
    requested && !("step" in request)
      ? namespaces.find((org) => org.id === requested || org.slug === requested)
          ?.id
      : undefined;
  const webBase = new URL(host.bases.web);
  const webRoot = `${webBase.host}${webBase.pathname.replace(/\/+$/u, "")}`;
  const t = await getTranslations();
  return (
    <CliCodeClient
      webBase={host.bases.web}
      reader={access.viewer.userId}
      returnPath={path}
      code={input.data.user_code}
      device={request.device_name}
      email={profile?.email ?? undefined}
      expires={request.expires_at}
      step={"step" in request ? request.step : undefined}
      initialNamespace={initialNamespace}
      namespaces={namespaces.map((org) => ({
        id: org.id,
        name: namespaceName(t, org),
        address: `${webRoot}${routePath("namespace", { namespace: org.slug })}`,
      }))}
      action={decideCliCodeAction.bind(
        null,
        input.data.user_code,
        path,
        namespaces.map(({ id }) => id),
      )}
    />
  );
});

export default withAreas(["account", "accountAccess"], Page);
