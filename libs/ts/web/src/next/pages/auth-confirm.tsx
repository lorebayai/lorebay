import { host } from "@host";
import { headers } from "next/headers";
import { getLocale } from "next-intl/server";
import type { ReactNode } from "react";

import { getProfile } from "../../api/accounts";
import {
  isReleased,
  releasedSurfaces,
  signUpOffered,
} from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import { readAccountDiscovery, readDiscovery } from "../../server/discovery";
import { gateConfirmation } from "../../server/gate";
import {
  heldRecovery,
  readRememberedRecoveryAccount,
} from "../../server/held-recovery";
import { AccountStoreUnreachable } from "../../server/session";
import { slotContext } from "../../slots";
import { emailInput } from "../../views/account/accounts/sign-up/account-validation";
import { confirmAuthAction } from "../actions/auth-confirm";
import { recoveryLinkAction } from "../actions/new-password";
import {
  emailSignUpOffered,
  entryAddress,
  hostedSignUpLink,
  recoveryOffered,
  releasedEntryAddress,
} from "../auth/account-entry";
import {
  confirmationKind,
  liveCookies,
  opaqueCode,
  readCookies,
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
import {
  AuthConfirmClient,
  EndedAuthLink,
  InvalidAuthLink,
} from "./auth-confirm-client";
import { NewPasswordClient } from "./new-password-client";

export const generateMetadata = authPageMetadata("auth_confirm");

const Page = withAuthPageRetry(async function AuthConfirmPage() {
  const { url } = await authRequest();
  const holdsCode =
    url.searchParams.has("code") || url.searchParams.has("email");
  const code = opaqueCode.safeParse(singleQuery(url.searchParams, "code"));
  const kind = confirmationKind.safeParse(
    singleQuery(url.searchParams, "kind"),
  );
  const access = await gateConfirmation(kind.success ? kind.data : undefined);
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const wrap = (page: ReactNode) => (
    <SignedOutLanguage show={!access.viewer} holdsCode={holdsCode}>
      {page}
    </SignedOutLanguage>
  );
  const discovery = await readAccountDiscovery();
  const released = releasedSurfaces(discovery);
  const forgotPassword = recoveryOffered(discovery)
    ? releasedEntryAddress("forgot_password", released)
    : undefined;
  const signInHref = releasedEntryAddress("sign_in", released);
  if (!code.success || !kind.success) {
    const recovery = kind.success && kind.data === "recovery" && forgotPassword;
    return wrap(
      <InvalidAuthLink
        href={recovery ? forgotPassword : signInHref}
        sendNewLink={Boolean(recovery)}
      />,
    );
  }
  const link = { code: code.data, kind: kind.data };
  const recoveryMode = discovery.capabilities.flow_modes.recovery;
  const hasReadRecoveryLink = host.auth.readRecoveryLink !== undefined;
  const remembered =
    kind.data === "recovery" && recoveryMode === "hosted"
      ? readRememberedRecoveryAccount(await headers())
      : undefined;
  // A consumed link whose first save failed still holds a usable session in cookies.
  const held =
    !remembered &&
    kind.data === "recovery" &&
    recoveryMode === "hosted" &&
    hasReadRecoveryLink
      ? heldRecovery(await readCookies(), code.data)
      : undefined;
  const recoveryState =
    !remembered && kind.data === "recovery" && !held
      ? await readRecoveryState(code.data)
      : undefined;
  if (recoveryMode !== "hosted" && recoveryState?.kind === "ended") {
    return wrap(
      <EndedAuthLink
        href={forgotPassword}
        signInHref={access.viewer ? undefined : signInHref}
      />,
    );
  }
  const heldSession = held
    ? await host.session.read(liveCookies(held))
    : undefined;
  if (heldSession?.kind === "unreachable") throw new AccountStoreUnreachable();
  const heldEmail =
    heldSession?.kind === "signed_in" && isReleased("profile", released)
      ? await call(getProfile, {}, { token: heldSession.accessToken })
          .then((profile) => profile.email ?? undefined)
          .catch((error: unknown) => {
            if (
              error instanceof WebApiError &&
              error.kind === "problem" &&
              error.status < 500
            )
              return undefined;
            throw error;
          })
      : undefined;
  const liveRecovery = remembered
    ? remembered.account
      ? {
          kind: "live" as const,
          email: remembered.account.email,
          ...(remembered.account.accountId && {
            accountId: remembered.account.accountId,
          }),
        }
      : undefined
    : recoveryState?.kind === "live"
      ? recoveryState
      : heldEmail && heldSession?.kind === "signed_in"
        ? {
            kind: "live" as const,
            email: heldEmail,
            accountId: heldSession.userId,
          }
        : undefined;
  let switchesBrowser = false;
  if (liveRecovery && access.viewer) {
    if (liveRecovery.accountId) {
      switchesBrowser = access.viewer.userId !== liveRecovery.accountId;
    } else if (isReleased("profile", released)) {
      const viewerEmail = await call(getProfile, {})
        .then((profile) => profile.email)
        .catch((error: unknown) => {
          if (error instanceof WebApiError) return null;
          throw error;
        });
      switchesBrowser =
        viewerEmail === null ||
        viewerEmail.toLowerCase() !== liveRecovery.email.toLowerCase();
    } else {
      switchesBrowser = true;
    }
  }
  const expected = liveRecovery
    ? {
        email: liveRecovery.email,
        ...(liveRecovery.accountId && { accountId: liveRecovery.accountId }),
      }
    : undefined;
  // A hosted reset is one form, and saving it uses the link.
  if (kind.data === "recovery" && recoveryMode === "hosted") {
    const locale = await getLocale();
    const ended = recoveryState?.kind === "ended";
    return wrap(
      <NewPasswordClient
        action={recoveryLinkAction.bind(null, code.data, expected)}
        passwordRule={host.passwordRule?.(locale).sentence}
        signInHref={ended && access.viewer ? undefined : signInHref}
        accountEmail={liveRecovery?.email}
        switchesBrowser={switchesBrowser}
        recovery={{
          forgotPasswordHref: entryAddress("forgot_password"),
          newerEmail: true,
          webBase: host.bases.web,
          replacesSession: true,
          expired: ended,
        }}
      />,
    );
  }
  if (!hostedSignUpLink(kind.data, discovery)) {
    const emailChange = kind.data === "email_change";
    const profileHref = emailChange
      ? releasedEntryAddress("settings_profile", released)
      : undefined;
    const signInTarget = emailChange
      ? releasedEntryAddress(
          "sign_in",
          released,
          profileHref ? new URL(profileHref).pathname : undefined,
        )
      : kind.data === "recovery"
        ? signInHref
        : undefined;
    return wrap(
      <AuthConfirmClient
        action={confirmAuthAction.bind(null, { ...link, expected })}
        kind={kind.data}
        newLinkHref={kind.data === "recovery" ? forgotPassword : signInHref}
        signInHref={signInTarget}
        profileHref={profileHref}
        accountEmail={liveRecovery?.email}
        switchesBrowser={switchesBrowser}
      />,
    );
  }
  const email = emailInput.safeParse(singleQuery(url.searchParams, "email"));
  if (!email.success) return wrap(<InvalidAuthLink href={signInHref} />);
  const signUpAgain =
    signUpOffered(discovery, false) && emailSignUpOffered(discovery)
      ? releasedEntryAddress("sign_up", released)
      : undefined;
  const locale = await getLocale();
  return wrap(
    <AuthConfirmClient
      action={confirmAuthAction.bind(null, { ...link, email: email.data })}
      kind={kind.data}
      newLinkHref={signUpAgain}
      newAccount={{
        email: email.data,
        notice: host.slots.newAccountNotice?.(
          slotContext(await readDiscovery(), null, null, locale),
        ),
        rule: host.passwordRule?.(locale).sentence,
        continueHref: entryAddress("start"),
        signInHref: releasedEntryAddress("sign_in", released),
        forgotPasswordHref: forgotPassword,
        inviteOnly: discovery.capabilities.sign_up === "invite_only",
      }}
    />,
  );
});

export default withAreas(["account"], Page);

async function readRecoveryState(code: string) {
  try {
    return await host.auth.readRecoveryLink?.(code);
  } catch {
    return { kind: "not_known" as const };
  }
}
