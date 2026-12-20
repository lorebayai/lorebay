import "server-only";

import { host } from "@host";
import { redirect } from "next/navigation";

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
import {
  call,
  callWithStatus,
  newIdempotencyKey,
  WebApiError,
} from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import { setupLinkOffer } from "../../server/setup-link";
import { newPasswordInput } from "../../views/account/accounts/sign-up/account-validation";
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
  const password =
    capabilities.flow_modes.recovery === "hosted"
      ? opaqueCode
      : newPasswordInput;
  const input = changePassword.input
    .extend({ code: opaqueCode, password })
    .safeParse({
      code,
      password: formText(form, "password") ?? "",
    });
  if (!input.success) return validationFailure(input.error);
  return localAuthAction(
    () => host.auth.recover({ step: "setup_password", ...input.data }),
    { device: true },
  );
}

type AcceptanceContext = {
  code: string;
  path: string;
  link: SetupLink;
  timeZone: string;
};

type OfferDraft = {
  revision: number;
  offer: SetupLinkOffer;
  acceptance: SetupLink["acceptance"];
  selected: string[];
  reloadRequired?: boolean;
};

export type AcceptSetupLinkResult = AuthState<
  { message: string; href: string },
  OfferDraft
>;
export type ConfirmSetupLinkResult = AuthState<"sent" | "resent", "sent">;

function mayUseSetupLink(path: string) {
  return readAuthPreamble(async () => {
    if (!(await authAccess("setup_link"))) return false;
    await requireViewer(path);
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

function offerDraft(
  link: SetupLink,
  timeZone: string,
  selected: readonly unknown[],
): OfferDraft {
  return {
    revision: link.revision,
    offer: setupLinkOffer(link, timeZone),
    acceptance: link.acceptance,
    selected:
      link.open_spaces
        ?.filter(({ id }) => selected.includes(id))
        .map(({ id }) => id) ?? [],
  };
}

async function refreshOffer(
  context: AcceptanceContext,
  shown: SetupLink,
  selected: readonly unknown[],
  detail: string | undefined,
): Promise<AcceptSetupLinkResult> {
  try {
    const updated = await call(getSetupLink, { code: context.code });
    if (updated.id !== context.link.id)
      return { ok: false, code: "not_found.generic" };
    return {
      ok: false,
      code: "person.setup_link_changed",
      detail,
      draft: offerDraft(updated, context.timeZone, selected),
    };
  } catch (error) {
    endSessionOnRefusal(error, context.path);
    const refusal = refused(error);
    if (
      !refusal.ok &&
      refusal.code !== "unavailable" &&
      !(error instanceof WebApiError && error.status >= 500)
    )
      return refusal;
    return {
      ok: false,
      code: "person.setup_link_changed",
      detail,
      draft: {
        ...offerDraft(shown, context.timeZone, selected),
        reloadRequired: true,
      },
    };
  }
}

export async function acceptSetupLinkAction(
  context: AcceptanceContext,
  previous: AcceptSetupLinkResult | null,
  form: FormData,
): Promise<AcceptSetupLinkResult> {
  if (!(await mayUseSetupLink(context.path)))
    return { ok: false, code: "unavailable" };
  const selected = form.getAll("spaces");
  if (formText(form, "refresh") === "yes")
    return refreshOffer(
      context,
      context.link,
      selected,
      previous?.ok === false ? previous.detail : undefined,
    );

  const revision = Number(formText(form, "revision"));
  let link = context.link;
  let result;
  let href;
  try {
    if (revision !== link.revision) {
      const current = await call(getSetupLink, { code: context.code });
      if (current.id !== link.id)
        return { ok: false, code: "not_found.generic" };
      link = current;
    }
    const draft = offerDraft(link, context.timeZone, selected);
    if (link.acceptance === "confirm_link_required")
      return { ok: false, code: "confirm_link_required", draft };
    if (revision === link.revision && draft.selected.length !== selected.length)
      return { ok: false, code: "validation.failed", draft };

    const input = acceptSetupLink.input.safeParse({
      namespace: link.tenant.slug,
      setup_link: link.id,
      revision,
      code: link.acceptance === "without_code" ? undefined : context.code,
      spaces: draft.selected.length ? draft.selected : undefined,
    });
    if (!input.success) return validationFailure(input.error);
    href = await destination(link.tenant.slug);
    result = await callWithStatus(acceptSetupLink, input.data, {
      idempotencyKey: newIdempotencyKey(),
    });
  } catch (error) {
    endSessionOnRefusal(error, context.path);
    const refusal = refused(error);
    if (!refusal.ok && refusal.code === "person.setup_link_changed")
      return refreshOffer(context, link, selected, refusal.detail);
    return { ...refusal, draft: offerDraft(link, context.timeZone, selected) };
  }
  if (result.status === 201) redirect(href);
  return { ok: true, value: { message: result.answer.message, href } };
}

export async function requestConfirmLinkAction(
  link: string,
  path: string,
  previous: ConfirmSetupLinkResult | null,
): Promise<ConfirmSetupLinkResult> {
  const sent = previous?.ok === true || previous?.draft === "sent";
  const draft = sent ? "sent" : undefined;
  if (!(await mayUseSetupLink(path)))
    return { ok: false, code: "unavailable", draft };
  try {
    await call(
      createConfirmLink,
      { link },
      { idempotencyKey: newIdempotencyKey() },
    );
    return { ok: true, value: sent ? "resent" : "sent" };
  } catch (error) {
    endSessionOnRefusal(error, path);
    return { ...refused(error), draft };
  }
}
