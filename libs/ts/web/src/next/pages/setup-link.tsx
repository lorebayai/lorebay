import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { getProfile, getSetupLink, type SetupLink } from "../../api/accounts";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import {
  projectSetupLink,
  readAccountDocument,
  readSetupCode,
  refusedSetupLink,
} from "../../server/account-document";
import { readAccountDiscovery, readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { setupLinkRefusal } from "../../views/account/accounts/setup-link/setup-link-state";
import { validation } from "../../views/account/accounts/sign-up/account-validation";
import {
  nativeSetupLinkOffer,
  offerDraft,
  requestConfirmLinkAction,
  setupLinkAccept,
  setupPasswordAction,
  type ConfirmSetupLinkResult,
  type SetupLinkViewer,
} from "../actions/setup-link";
import { entryAddress } from "../auth/account-entry";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignedOutLanguage } from "../auth/signed-out-language";
import { withAreas } from "../messages";
import { NewPasswordClient, SetupLinkRefused } from "./new-password-client";
import { SetupLinkClient } from "./setup-link-client";
import { SignUpPageContent } from "./sign-up";

export const generateMetadata = authPageMetadata("sign_in_setup");

const Page = withAuthPageRetry(async function SetupLinkPage() {
  const access = await gate("setup_link");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const holdsCode =
    url.searchParams.has("code") || url.searchParams.has("email");
  const code = readSetupCode(url.searchParams);
  const signInHref = access.viewer ? undefined : entryAddress("sign_in");
  if (!code)
    return (
      <SignedOutLanguage show={!access.viewer} holdsCode={holdsCode}>
        <SetupLinkRefused state="ended" signInHref={signInHref} />
      </SignedOutLanguage>
    );
  if (access.viewer)
    return signedInSetupLink(
      code,
      { path, viewerId: access.viewer.userId },
      holdsCode,
    );
  const document = await readAccountDocument();
  const link =
    document?.setup ??
    // The cookie may still hold a token the server refuses, which would refuse this read too.
    (await call(getSetupLink, { code }, { token: null })
      .then(projectSetupLink)
      .catch((error: unknown) => {
        endSessionOnRefusal(error, path);
        const refused = refusedSetupLink(error);
        if (refused) return refused;
        throw error;
      }));

  const body =
    link.kind === "account" ? (
      await passwordPage(code, signInHref)
    ) : link.kind === "namespace" ? (
      await SignUpPageContent({
        setup: { code },
        entry: { org: link.org, namesAddress: link.namesAddress },
      })
    ) : (
      <SetupLinkRefused
        state={link.kind}
        sentence={link.sentence}
        signInHref={signInHref}
      />
    );
  return (
    <SignedOutLanguage show holdsCode={holdsCode}>
      {body}
    </SignedOutLanguage>
  );
});

async function passwordPage(code: string, signInHref?: string) {
  const { capabilities } = await readAccountDiscovery();
  const passwordRule =
    capabilities.flow_modes.recovery === "hosted"
      ? undefined
      : (await getTranslations())(validation.passwordRule);
  return (
    <NewPasswordClient
      action={setupPasswordAction.bind(null, code)}
      signInHref={signInHref}
      passwordRule={passwordRule}
    />
  );
}

async function signedInSetupLink(
  code: string,
  viewer: SetupLinkViewer,
  holdsCode: boolean,
) {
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
    return (
      <SignedOutLanguage show={false} holdsCode={holdsCode}>
        {await passwordPage(code)}
      </SignedOutLanguage>
    );

  const discovery = await readDiscovery();
  const profile =
    !postedOffer && link && isReleased("profile", releasedSurfaces(discovery))
      ? await call(getProfile, {})
      : undefined;
  const timeZone = postedOffer?.timeZone ?? profile?.time_zone ?? "UTC";
  const email = postedOffer?.email ?? profile?.email ?? undefined;
  const id = link?.id;
  const locale = await getLocale();

  async function confirmAction(
    previous: ConfirmSetupLinkResult | null,
    form: FormData,
  ) {
    "use server";
    return requestConfirmLinkAction(viewer, id, previous, form);
  }

  return (
    <SetupLinkClient
      webBase={host.bases.web}
      reader={viewer.viewerId}
      returnPath={viewer.path}
      initial={link && offerDraft(locale, link, timeZone, [], email)}
      initialRefusal={refusal}
      canSend={discovery.capabilities.notifier_channels.includes("email")}
      acceptAction={setupLinkAccept(
        link && { ...viewer, link, code, timeZone, email },
      )}
      confirmAction={confirmAction}
    />
  );
}

export default withAreas(["account"], Page);
