import { getSetupLink } from "../../api/accounts";
import { call } from "../../server/caller";
import {
  endedSetupLink,
  projectSetupLink,
  readAccountDocument,
  readSetupCode,
} from "../../server/account-document";
import { readAccountDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { passwordRule } from "../../views/account/accounts/sign-up/account-validation";
import { setupPasswordAction } from "../actions/setup-link";
import { StripCode } from "../auth/auth-forms";
import {
  AuthLinkNotice,
  authRequest,
  withAuthPageRetry,
} from "../auth/auth-page";
import { NewPasswordClient, SetupLinkEnded } from "./new-password-client";
import { noticeWayBack } from "./notice-namespace";
import { SignUpPageContent } from "./sign-up";

export { generateMetadata } from "../auth/auth-page";

export default withAuthPageRetry(async function SetupLinkPage() {
  const access = await gate("setup_link");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const code = readSetupCode(url.searchParams);
  if (!code) return <SetupLinkEnded />;
  const document = await readAccountDocument();
  const link =
    document?.setup ??
    (await call(getSetupLink, { code })
      .then(projectSetupLink)
      .catch((error: unknown) => {
        endSessionOnRefusal(error, path);
        const ended = endedSetupLink(error);
        if (ended) return ended;
        throw error;
      }));
  if (link.kind === "ended") return <SetupLinkEnded sentence={link.sentence} />;

  if (link.kind === "account") {
    const { capabilities } = await readAccountDiscovery();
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
        <LinkNoticeView
          address={url.href}
          frame="standalone"
          back={noticeWayBack()}
        />
      </>
    );
  }
  return SignUpPageContent({
    setup: { code },
    entry: { org: link.org, namesAddress: link.namesAddress },
  });
});
