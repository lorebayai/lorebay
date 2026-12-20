import { getProfile, getSetupLink, type SetupLink } from "../../api/accounts";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import {
  endedSetupLink,
  projectSetupLink,
  readAccountDocument,
  readSetupCode,
} from "../../server/account-document";
import { readAccountDiscovery, readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { setupLinkOffer } from "../../server/setup-link";
import { setupLinkRefusal } from "../../views/account/accounts/setup-link/setup-link-state";
import { passwordRule } from "../../views/account/accounts/sign-up/account-validation";
import {
  acceptSetupLinkAction,
  requestConfirmLinkAction,
  setupPasswordAction,
  type AcceptSetupLinkResult,
  type ConfirmSetupLinkResult,
} from "../actions/setup-link";
import { signOutAction } from "../actions/shell";
import {
  AuthLinkNotice,
  authRequest,
  withAuthPageRetry,
} from "../auth/auth-page";
import { NewPasswordClient, SetupLinkEnded } from "./new-password-client";
import { SetupLinkClient, SetupLinkProblem } from "./setup-link-client";
import { SignUpPageContent } from "./sign-up";

export { generateMetadata } from "../auth/auth-page";

export default withAuthPageRetry(async function SetupLinkPage() {
  const access = await gate("setup_link");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const code = readSetupCode(url.searchParams);
  if (!code) return <SetupLinkEnded />;
  if (access.viewer) return signedInSetupLink(code, path);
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

  if (link.kind === "account") return passwordPage(code);
  return SignUpPageContent({
    setup: { code },
    entry: { org: link.org, namesAddress: link.namesAddress },
  });
});

async function passwordPage(code: string) {
  const { capabilities } = await readAccountDiscovery();
  return (
    <NewPasswordClient
      action={setupPasswordAction.bind(null, code)}
      passwordRule={
        capabilities.flow_modes.recovery === "hosted" ? undefined : passwordRule
      }
    />
  );
}

async function signedInSetupLink(code: string, path: string) {
  let link;
  try {
    link = await call(getSetupLink, { code });
  } catch (error) {
    endSessionOnRefusal(error, path);
    if (!(error instanceof WebApiError)) throw error;
    const refusal = setupLinkRefusal(error.code, error.detail);
    if (!refusal) throw error;
    return <SetupLinkProblem {...refusal} />;
  }
  if (projectSetupLink(link).kind === "account") return passwordPage(code);
  return setupLinkOfferPage(link, code, path);
}

async function setupLinkOfferPage(link: SetupLink, code: string, path: string) {
  const discovery = await readDiscovery();
  const profile = isReleased("profile", releasedSurfaces(discovery))
    ? await call(getProfile, {})
    : undefined;
  const timeZone = profile?.time_zone ?? "UTC";
  const id = link.id;

  async function accept(
    previous: AcceptSetupLinkResult | null,
    form: FormData,
  ) {
    "use server";
    return acceptSetupLinkAction(
      { link, code, path, timeZone },
      previous,
      form,
    );
  }
  async function confirm(previous: ConfirmSetupLinkResult | null) {
    "use server";
    return requestConfirmLinkAction(id, path, previous);
  }
  async function switchAccount() {
    "use server";
    return signOutAction(path);
  }

  return (
    <SetupLinkClient
      initial={{
        offer: setupLinkOffer(link, timeZone),
        revision: link.revision,
        acceptance: link.acceptance,
      }}
      email={profile?.email ?? undefined}
      canSend={discovery.capabilities.notifier_channels.includes("email")}
      accept={accept}
      confirm={confirm}
      switchAccount={switchAccount}
    />
  );
}
