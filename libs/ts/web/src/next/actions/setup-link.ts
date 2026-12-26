import { getLocale } from "next-intl/server";
import "server-only";

import { host } from "@host";
import { headers } from "next/headers";
import { redirect } from "next/navigation";

import { z } from "zod";

import {
  changePassword,
  createConfirmLink,
  getSetupLink,
  type SetupLink,
} from "../../api/accounts";
import { acceptSetupLink } from "../../api/people";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import { call, callWithStatus, WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import { setupLinkOffer } from "../../server/setup-link";
import {
  newPasswordInput,
  validation,
} from "../../views/account/accounts/sign-up/account-validation";
import type { SetupLinkOffer } from "../../views/account/accounts/setup-link/setup-link-view";
import {
  authAccess,
  formText,
  localAuthAction,
  opaqueCode,
  readAuthPreamble,
  refused,
  validationFailure,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";
import {
  acceptAttempt,
  submissionKey,
  type AcceptAttempt,
} from "../auth/setup-link-submission";
import { signOutAction } from "./shell";

const hostedRequiredPassword = z
  .string()
  .min(1, validation.setupPasswordEmpty)
  .refine((value) => value.trim() !== "", validation.setupPasswordInvalid);

const alreadyInValues = z.object({ name: z.string(), org: z.string() });

export async function setupPasswordAction(
  code: string,
  _previous: AuthState<AuthFlow> | null,
  form: FormData,
): Promise<AuthState<AuthFlow>> {
  "use server";
  if (!(await readAuthPreamble(() => authAccess("setup_link"))))
    return { ok: false, code: "unavailable" };
  if (!opaqueCode.safeParse(code).success)
    return { ok: false, code: "setup_link.ended" };
  const discovery = await readAuthPreamble(readDiscovery);
  if (!discovery) return { ok: false, code: "unavailable" };
  const { capabilities } = discovery;
  const hosted = capabilities.flow_modes.recovery === "hosted";
  const password = hosted ? hostedRequiredPassword : newPasswordInput;
  const input = changePassword.input
    .extend({ code: opaqueCode, password })
    .safeParse({
      code,
      password: formText(form, "password") ?? "",
    });
  if (!input.success) return validationFailure(input.error);
  return localAuthAction(
    () => host.auth.recover({ step: "setup_password", ...input.data }),
    { device: true, builtInPassword: hosted ? undefined : input.data.password },
  );
}

export type SetupLinkViewer = {
  path: string;
  viewerId: string;
};

type AcceptanceContext = SetupLinkViewer & {
  code: string;
  email?: string;
  link: SetupLink;
  timeZone: string;
};

export type OfferDraft = {
  revision: number;
  offer: SetupLinkOffer;
  acceptance: SetupLink["acceptance"];
  selected: string[];
  submit?: AcceptSetupLink;
  reloadRequired?: boolean;
};

type JoinedResult = { organization: string; href: string } & (
  | { state: "joined"; skippedSpaces: string[] }
  | {
      state: "already_in";
      message: string;
      messageValues?: z.output<typeof alreadyInValues>;
    }
);

export type AcceptSetupLinkResult = AuthState<JoinedResult, OfferDraft> & {
  attempt?: AcceptAttempt;
};
export type AcceptSetupLink = (
  previous: AcceptSetupLinkResult | null,
  form: FormData,
) => Promise<AcceptSetupLinkResult>;

export type ConfirmSetupLinkResult = AuthState<"sent" | "resent", "sent"> & {
  key?: string;
};

// Native actions and their page render share request headers. Keep the retry offer on that request.
const nativeOffers = new WeakMap<object, AcceptanceContext>();

export async function nativeSetupLinkOffer(
  code: string,
  viewer: SetupLinkViewer,
) {
  const offer = nativeOffers.get(await headers());
  if (offer?.code === code && offer.viewerId === viewer.viewerId) return offer;
}

async function continueOffer(context: AcceptanceContext, draft: OfferDraft) {
  const request = await headers();
  if (request.has("next-action"))
    return { ...draft, submit: setupLinkAccept(context) };
  nativeOffers.set(request, context);
  return draft;
}

function mayUseSetupLink({ path, viewerId }: SetupLinkViewer) {
  return readAuthPreamble(async () => {
    if (!(await authAccess("setup_link"))) return false;
    if ((await requireViewer(path)).userId !== viewerId) redirect(path);
    return true;
  });
}

async function destination(slug: string): Promise<string> {
  const released = await readReleasedSurfaces();
  if (isReleased("namespace_page", released))
    return webAddress(host.bases, routePath("namespace", { namespace: slug }))
      .href;
  const entry = isReleased("home", released)
    ? "home"
    : isReleased("inbox", released)
      ? "inbox"
      : "start";
  const url = webAddress(host.bases, routePath(entry));
  url.searchParams.set("namespace", slug);
  return url.href;
}

export function offerDraft(
  locale: string,
  link: SetupLink,
  timeZone: string,
  selected: readonly unknown[],
  email?: string,
): OfferDraft {
  const offer = setupLinkOffer(locale, link, timeZone);
  return {
    revision: link.revision,
    offer: { ...offer, email },
    acceptance: link.acceptance,
    selected:
      offer.openSpaces
        ?.filter(({ id }) => selected.includes(id))
        .map(({ id }) => id) ?? [],
  };
}

async function refreshOffer(
  context: AcceptanceContext,
  draft: OfferDraft,
  failure?: { code: string; detail?: string },
): Promise<AcceptSetupLinkResult> {
  const missingChoice = failure?.code === "not_found.generic";
  try {
    const updated = await call(getSetupLink, { code: context.code });
    if (updated.id !== context.link.id)
      return { ok: false, code: "not_found.generic" };
    return {
      ok: false,
      code: "person.setup_link_changed",
      detail: failure?.detail,
      messageKey: missingChoice
        ? "web.account.setupLink.openSpacesChanged"
        : undefined,
      draft: await continueOffer(
        { ...context, link: updated },
        offerDraft(
          await getLocale(),
          updated,
          context.timeZone,
          draft.selected,
          context.email,
        ),
      ),
    };
  } catch (error) {
    endSessionOnRefusal(error, context.path);
    if (!(error instanceof WebApiError)) throw error;
    if (!uncertain(error)) {
      return {
        ...refused(error),
        draft: await continueOffer(context, draft),
      };
    }
    return {
      ...(missingChoice
        ? refused(error)
        : {
            ok: false as const,
            code: "person.setup_link_changed",
            detail: failure?.detail,
          }),
      draft: await continueOffer(context, { ...draft, reloadRequired: true }),
    };
  }
}

// The same action identity restores native form state even after the read refuses the link.
export function setupLinkAccept(context?: AcceptanceContext): AcceptSetupLink {
  return async function accept(previous, form) {
    "use server";
    if (!context) return { ok: false, code: "not_found.generic" };
    return acceptSetupLinkAction(context, previous, form);
  };
}

function uncertain(error: WebApiError) {
  return error.kind !== "problem" || error.status >= 500;
}

async function acceptSetupLinkAction(
  context: AcceptanceContext,
  previous: AcceptSetupLinkResult | null,
  form: FormData,
): Promise<AcceptSetupLinkResult> {
  const { code, link, path, timeZone } = context;
  const attempt = acceptAttempt(form, previous?.attempt);
  const draft = {
    ...offerDraft(
      await getLocale(),
      link,
      timeZone,
      attempt?.spaces ?? [],
      context.email,
    ),
    reloadRequired: previous?.draft?.reloadRequired,
  };
  if (!(await mayUseSetupLink(context)))
    return {
      ok: false,
      code: "unavailable",
      draft: await continueOffer(context, draft),
      attempt: previous?.attempt,
    };
  if (draft.reloadRequired || formText(form, "refresh") === "yes")
    return refreshOffer(
      context,
      draft,
      previous?.ok === false ? previous : undefined,
    );

  const revision = Number(formText(form, "revision"));
  if (link.acceptance === "confirm_link_required")
    return { ok: false, code: "confirm_link_required", draft };
  if (
    !attempt ||
    revision !== link.revision ||
    draft.selected.length !== attempt.spaces.length
  )
    return {
      ok: false,
      code: "validation.failed",
      draft: await continueOffer(context, draft),
    };
  const input = acceptSetupLink.input.safeParse({
    namespace: link.tenant.id,
    setup_link: link.id,
    revision,
    code: link.acceptance === "without_code" ? undefined : code,
    spaces: draft.selected.length ? draft.selected : undefined,
  });
  if (!input.success)
    return {
      ...validationFailure(input.error),
      draft: await continueOffer(context, draft),
    };

  let result;
  let href;
  try {
    href = await destination(link.tenant.id);
    result = await callWithStatus(acceptSetupLink, input.data, {
      idempotencyKey: attempt.key,
    });
  } catch (error) {
    endSessionOnRefusal(error, path);
    if (!(error instanceof WebApiError)) throw error;
    const refusal = refused(error);
    if (
      !refusal.ok &&
      (refusal.code === "person.setup_link_changed" ||
        refusal.code === "not_found.generic")
    )
      return refreshOffer(context, draft, refusal);
    return {
      ...refusal,
      draft: await continueOffer(context, draft),
      attempt: uncertain(error) ? attempt : undefined,
    };
  }
  if (result.status === 201) {
    const joined = new Set(result.answer.spaces?.map(({ id }) => id));
    const skippedSpaces =
      draft.offer.openSpaces
        ?.filter(({ id }) => draft.selected.includes(id) && !joined.has(id))
        .map(({ name }) => name) ?? [];
    if (!skippedSpaces.length) redirect(href);

    const request = await headers();
    if (!request.has("next-action")) nativeOffers.set(request, context);
    return {
      ok: true,
      value: {
        state: "joined",
        organization: link.tenant.name,
        href,
        skippedSpaces,
      },
    };
  }
  const parsedValues =
    result.answer.message_code === "person.already_in"
      ? alreadyInValues.safeParse(result.answer.message_values)
      : undefined;
  return {
    ok: true,
    value: {
      state: "already_in",
      message: result.answer.message,
      messageValues: parsedValues?.data,
      organization: parsedValues?.success
        ? parsedValues.data.org
        : link.tenant.name,
      href,
    },
  };
}

export async function requestConfirmLinkAction(
  viewer: SetupLinkViewer,
  link: string | undefined,
  previous: ConfirmSetupLinkResult | null,
  form: FormData,
): Promise<ConfirmSetupLinkResult> {
  const sent = previous?.ok === true || previous?.draft === "sent";
  const draft = sent ? "sent" : undefined;
  if (!(await mayUseSetupLink(viewer)))
    return { ok: false, code: "unavailable", draft, key: previous?.key };
  if (formText(form, "switchAccount") === "yes")
    return signOutAction(viewer.path);
  if (!link)
    return sent
      ? { ok: true, value: "resent" }
      : { ok: false, code: "not_found.generic" };
  const key = submissionKey(form, previous?.key);
  try {
    await call(createConfirmLink, { link }, { idempotencyKey: key });
    return { ok: true, value: sent ? "resent" : "sent" };
  } catch (error) {
    endSessionOnRefusal(error, viewer.path);
    if (!(error instanceof WebApiError)) throw error;
    return {
      ...refused(error),
      draft,
      key: uncertain(error) ? key : undefined,
    };
  }
}
