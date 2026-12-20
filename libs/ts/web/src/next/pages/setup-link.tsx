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
import { setupLinkRefusal } from "../../views/account/accounts/setup-link/setup-link-state";
import { passwordRule } from "../../views/account/accounts/sign-up/account-validation";
import {
  nativeSetupLinkOffer,
  offerDraft,
  requestConfirmLinkAction,
  setupLinkAccept,
  setupPasswordAction,
  type ConfirmSetupLinkResult,
  type SetupLinkViewer,
} from "../actions/setup-link";
import {
  AuthLinkNotice,
  authRequest,
  withAuthPageRetry,
} from "../auth/auth-page";
import { NewPasswordClient, SetupLinkEnded } from "./new-password-client";
import { SetupLinkClient } from "./setup-link-client";
import { SignUpPageContent } from "./sign-up";

export { generateMetadata } from "../auth/auth-page";

export default withAuthPageRetry(async function SetupLinkPage() {
  const access = await gate("setup_link");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const code = readSetupCode(url.searchParams);
  if (!code) return <SetupLinkEnded />;
  if (access.viewer)
    return signedInSetupLink(code, { path, viewerId: access.viewer.userId });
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

async function signedInSetupLink(code: string, viewer: SetupLinkViewer) {
  const postedOffer = await nativeSetupLinkOffer(code, viewer);
  let link: SetupLink | undefined;
  let refusal;
  try {
    link = postedOffer?.link ?? (await call(getSetupLink, { code }));
  } catch (error) {
    endSessionOnRefusal(error, viewer.path);
    if (!(error instanceof WebApiError)) throw error;
    refusal = setupLinkRefusal(error.code, error.detail);
    if (!refusal) throw error;
  }
  if (link && projectSetupLink(link).kind === "account")
    return passwordPage(code);

  const discovery = await readDiscovery();
  const profile =
    !postedOffer && link && isReleased("profile", releasedSurfaces(discovery))
      ? await call(getProfile, {})
      : undefined;
  const timeZone = postedOffer?.timeZone ?? profile?.time_zone ?? "UTC";
  const email = postedOffer?.email ?? profile?.email ?? undefined;
  const id = link?.id;

  async function confirmAction(
    previous: ConfirmSetupLinkResult | null,
    form: FormData,
  ) {
    "use server";
    return requestConfirmLinkAction(viewer, id, previous, form);
  }

  return (
    <SetupLinkClient
      initial={link && offerDraft(link, timeZone, [], email)}
      initialRefusal={refusal}
      canSend={discovery.capabilities.notifier_channels.includes("email")}
      acceptAction={setupLinkAccept(
        link && { ...viewer, link, code, timeZone, email },
      )}
      confirmAction={confirmAction}
    />
  );
}
