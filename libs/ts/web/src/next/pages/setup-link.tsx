import { getSetupLink } from "../../api/accounts";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { passwordRule } from "../../views/account/accounts/sign-up/account-validation";
import { setupPasswordAction } from "../actions/setup-link";
import { opaqueCode } from "../auth/auth-action";
import { StripCode } from "../auth/auth-forms";
import { AuthLinkNotice, authRequest, singleQuery } from "../auth/auth-page";
import { NewPasswordClient, SetupLinkEnded } from "./new-password-client";
import { SignUpPageContent } from "./sign-up";

export { generateMetadata } from "../auth/auth-page";

export default async function SetupLinkPage() {
  const access = await gate("setup_link");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const input = getSetupLink.input.extend({ code: opaqueCode }).safeParse({
    code: singleQuery(url.searchParams, "code"),
  });
  if (!input.success) return <SetupLinkEnded />;
  const { code } = input.data;
  let link;
  try {
    link = await call(getSetupLink, input.data);
  } catch (error) {
    endSessionOnRefusal(error, path);
    if (error instanceof WebApiError && error.code === "setup_link.ended")
      return <SetupLinkEnded sentence={error.detail} />;
    if (error instanceof WebApiError && error.code === "not_found.generic")
      return <SetupLinkEnded />;
    throw error;
  }

  if (link.name !== undefined || link.username !== undefined) {
    const { capabilities } = await readDiscovery();
    return (
      <NewPasswordClient
        action={setupPasswordAction.bind(null, code)}
        passwordRule={
          capabilities.flow_modes.recovery === "hosted"
            ? undefined
            : passwordRule
        }
      />
    );
  }

  if (access.viewer) {
    url.searchParams.delete("code");
    return (
      <>
        <StripCode />
        <LinkNoticeView address={url.href} frame="standalone" />
      </>
    );
  }
  return (
    <>
      <StripCode />
      <SignUpPageContent
        setup={{ code }}
        entry={{ org: link.tenant.name, namesAddress: link.names_address }}
      />
    </>
  );
}
