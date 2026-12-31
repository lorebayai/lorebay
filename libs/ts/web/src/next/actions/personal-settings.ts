"use server";

import { host } from "@host";
import { getLocale } from "next-intl/server";
import { cookies, headers } from "next/headers";
import { redirect, RedirectType } from "next/navigation";
import { z } from "zod";

import {
  changeAppearance,
  changePassword,
  changeProfile,
  deleteAccount,
  deleteSession,
} from "../../api/accounts";
import { changeNotificationSettings } from "../../api/notifications";
import { emailOffered, isReleased } from "../../capabilities";
import type { WebMessageKey } from "../../../messages";
import { matchRoute, routePath } from "../../routes";
import {
  accountDeletedCookie,
  accountDeletedCookiePath,
  requestAddress,
  returnAddress,
  webAddress,
} from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { configuredLocales } from "../../server/configured-locales";
import { acceptedLanguages, matchedLocale } from "../../server/locale";
import { getConfig } from "../../server/config";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import {
  clearPasswordResume,
  freshChallengeCookie,
  passwordResumeCookie,
} from "../../server/fresh-challenge";
import { signOutChanges } from "../../server/sign-out";
import { gate, getAcceptedViewer, isDeletedSignIn } from "../../server/gate";
import { passwordRefusalAddress, requireViewer } from "../../server/session";
import {
  newIdempotencyKey,
  type ActionResult,
} from "../../shell/action-result";
import { answerAction } from "./answer-action";

export type ProfileActionResult =
  | ActionResult<z.output<typeof changeProfile.answer>>
  | {
      ok: false;
      code: string;
      detail?: string;
      messageKey?: WebMessageKey;
      suggestion?: string;
      retryAt?: string;
    };

export type DeleteSessionActionResult = ActionResult<
  z.output<typeof deleteSession.answer>
>;

export type ChangePasswordActionResult = ActionResult<
  z.output<typeof changePassword.answer>
> & {
  held?: { key: string };
};

export type DeleteAccountActionResult = ActionResult<
  z.output<typeof deleteAccount.answer>
> & {
  held?: { key: string };
};

export type AppearanceActionResult = ActionResult<
  z.output<typeof changeAppearance.answer>
>;

export type NotificationSettingsActionResult = ActionResult<
  z.output<typeof changeNotificationSettings.answer>
>;

const updateProfileMeta = {
  viewerId: z.string().min(1),
  idempotencyKey: z.uuidv7(),
  returnPath: z.enum([routePath("settings"), routePath("settings_profile")]),
};

const updateProfileInput = z.union([
  z
    .object({
      ...updateProfileMeta,
      email: z.string().trim().min(1),
    })
    .strict(),
  z
    .object({
      ...updateProfileMeta,
      name: z.string().optional(),
      username: z.string().optional(),
      time_zone: z.string().optional(),
    })
    .strict()
    .refine(
      ({ name, username, time_zone }) =>
        name !== undefined || username !== undefined || time_zone !== undefined,
      { error: "No profile changes were provided." },
    ),
]);

const recordOfferedTimeZoneInput = z
  .object({
    viewerId: z.string().min(1),
    idempotencyKey: z.uuidv7(),
    returnPath: z.enum([routePath("settings"), routePath("settings_profile")]),
    time_zone_offered: z.string().min(1),
  })
  .strict();

const deleteSessionInput = z
  .object({
    viewerId: z.string().min(1),
    idempotencyKey: z.uuidv7(),
    returnPath: z.literal(routePath("settings_security")),
    target: z.union([z.literal("others"), z.uuid()]),
  })
  .strict();

const changePasswordInput = z
  .object({
    viewerId: z.string().min(1),
    idempotencyKey: z.uuidv7(),
    returnPath: z.literal(routePath("settings_security")),
    password: z.string(),
    outcomeUnconfirmed: z.boolean().optional(),
  })
  .strict();

const deleteAccountInput = z
  .object({
    viewerId: z.string().min(1),
    idempotencyKey: z.uuidv7(),
    returnPath: z.string().refine((path) => {
      const match = matchRoute(path);
      return (
        match !== null &&
        path === routePath(match.id, match.params) &&
        (match.id === "settings" ||
          match.id === "settings_profile" ||
          (match.id === "step_up_link" &&
            /^[0-9a-hjkmnp-tv-z]{8}$/u.test(match.params.token ?? "")))
      );
    }),
    confirm: z.string(),
  })
  .strict();

const notificationSettingsDigestInput = z
  .object({
    frequency: z.enum(["daily", "weekly", "off"]).optional(),
    hour: z
      .string()
      .regex(/^(?:[01][0-9]|2[0-3]):00$/)
      .optional(),
    skip_quiet_days: z.enum(["on", "off"]).optional(),
  })
  .strict();

function hasDefinedDigestField(
  digest: z.infer<typeof notificationSettingsDigestInput> | undefined,
): boolean {
  if (!digest) return false;
  return (
    digest.frequency !== undefined ||
    digest.hour !== undefined ||
    digest.skip_quiet_days !== undefined
  );
}

const changeNotificationSettingsInput = z
  .object({
    viewerId: z.string().min(1),
    idempotencyKey: z.uuidv7(),
    returnPath: z.literal(routePath("settings_notifications")),
    waiting_on_you: z.enum(["on", "off"]).optional(),
    digest: notificationSettingsDigestInput.optional(),
  })
  .strict()
  .refine(
    ({ waiting_on_you, digest }) =>
      waiting_on_you !== undefined || hasDefinedDigestField(digest),
    { error: "No notification preference changes were provided." },
  );

/** `path` naming the posting page's namespace, so signing in again keeps it. */
async function inPageNamespace(path: string) {
  const { searchParams } = new URL(await requestAddress(), host.bases.web);
  const namespace = searchParams.get("namespace");
  return namespace
    ? `${path}?namespace=${encodeURIComponent(namespace)}`
    : path;
}

export async function updateProfileAction(
  raw: z.input<typeof changeProfile.input> & {
    viewerId: string;
    idempotencyKey: string;
    returnPath: string;
  },
): Promise<ProfileActionResult> {
  const parsed = updateProfileInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.profile.saved.checkInput",
    };
  }
  const { viewerId, idempotencyKey, returnPath } = parsed.data;
  const email = "email" in parsed.data ? parsed.data.email : undefined;
  const name = "name" in parsed.data ? parsed.data.name : undefined;
  const username = "username" in parsed.data ? parsed.data.username : undefined;
  const time_zone =
    "time_zone" in parsed.data ? parsed.data.time_zone : undefined;
  const route =
    returnPath === routePath("settings") ? "settings" : "settings_profile";

  let suggestion: string | undefined;
  let retryAt: string | undefined;
  let refusalKey: WebMessageKey | undefined;
  const result = await answerAction(
    async (): Promise<
      { done: z.output<typeof changeProfile.answer> } | { refused: WebApiError }
    > => {
      const viewer = await requireViewer(await inPageNamespace(returnPath));
      if (viewer.userId !== viewerId) {
        refusalKey = "web.account.profile.saved.viewerChanged";
        throw new WebApiError(409, "viewer.changed", "problem");
      }
      const [access, discovery] = await Promise.all([
        gate(route),
        readDiscovery(),
      ]);
      if (access.kind !== "open") {
        refusalKey = "web.account.profile.saved.unavailable";
        throw new WebApiError(501, "server.feature_unsupported", "problem");
      }
      if (
        email !== undefined &&
        !discovery.capabilities.account.includes("email_change")
      ) {
        refusalKey = "web.account.profile.saved.emailUnavailable";
        throw new WebApiError(501, "server.feature_unsupported", "problem");
      }
      if (
        username !== undefined &&
        !discovery.capabilities.account.includes("username_change")
      ) {
        refusalKey = "web.account.profile.saved.usernameUnavailable";
        throw new WebApiError(409, "profile.username_fixed", "problem");
      }
      const patch: z.input<typeof changeProfile.input> =
        email !== undefined
          ? { email }
          : {
              ...(name !== undefined ? { name } : {}),
              ...(username !== undefined ? { username } : {}),
              ...(time_zone !== undefined ? { time_zone } : {}),
            };
      try {
        return { done: await call(changeProfile, patch, { idempotencyKey }) };
      } catch (error) {
        if (error instanceof WebApiError) {
          suggestion = error.suggestion;
          if (error.code === "sign_in.locked") retryAt = error.retryAt;
          if (email !== undefined) {
            const challenge = freshChallengeCookie(error);
            if (challenge) (await cookies()).set(challenge);
            // Thrown, `answerAction` would redirect before the page holds the change.
            if (error.code === "session.fresh_sign_in_required") {
              return { refused: error };
            }
          }
        }
        throw error;
      }
    },
    { messageKey: "web.account.profile.saved.failed" },
  );

  if (result.ok) {
    const { value } = result;
    if ("done" in value) return { ok: true, value: value.done };
    return {
      ok: false,
      code: "session.fresh_sign_in_required",
      detail: value.refused.detail,
    };
  }
  const fieldDetail = result.fieldErrors?.[0]?.detail;
  return {
    ok: false,
    code: result.code,
    detail: fieldDetail ?? result.detail,
    messageKey: fieldDetail ? undefined : (refusalKey ?? result.messageKey),
    suggestion,
    retryAt,
  };
}

export async function recordOfferedTimeZoneAction(raw: {
  viewerId: string;
  idempotencyKey: string;
  returnPath: string;
  time_zone_offered: string;
}): Promise<ActionResult> {
  const parsed = recordOfferedTimeZoneInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.profile.saved.checkInput",
    };
  }
  const { viewerId, idempotencyKey, returnPath, time_zone_offered } =
    parsed.data;
  const route =
    returnPath === routePath("settings") ? "settings" : "settings_profile";
  return answerAction(async () => {
    const viewer = await requireViewer(await inPageNamespace(returnPath));
    if (viewer.userId !== viewerId) {
      throw new WebApiError(
        409,
        "viewer.changed",
        "problem",
        "Your signed-in account changed. Reload the page to continue.",
      );
    }
    const access = await gate(route);
    if (access.kind !== "open") {
      throw new WebApiError(
        501,
        "server.feature_unsupported",
        "problem",
        "Profile changes aren’t available on this web host.",
      );
    }
    await call(changeAppearance, { time_zone_offered }, { idempotencyKey });
    return undefined;
  }, "We couldn’t save your profile. Try again.");
}

export async function deleteSessionAction(raw: {
  viewerId: string;
  idempotencyKey: string;
  returnPath: string;
  target: string;
}): Promise<DeleteSessionActionResult> {
  const parsed = deleteSessionInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.security.signOut.cannotEnd",
    };
  }
  const { viewerId, idempotencyKey, returnPath, target } = parsed.data;
  let refusalKey: WebMessageKey | undefined;
  const result = await answerAction(
    async () => {
      const viewer = await requireViewer(await inPageNamespace(returnPath));
      if (viewer.userId !== viewerId) {
        refusalKey = "web.account.profile.saved.viewerChanged";
        throw new WebApiError(409, "viewer.changed", "problem");
      }
      const [access, released] = await Promise.all([
        gate("settings_security"),
        readReleasedSurfaces(),
      ]);
      if (
        access.kind !== "open" ||
        !isReleased("sign_in_security", released) ||
        !isReleased("sign_in", released)
      ) {
        refusalKey = "web.account.security.signOut.unavailable";
        throw new WebApiError(501, "server.feature_unsupported", "problem");
      }
      return await call(deleteSession, { session: target }, { idempotencyKey });
    },
    { messageKey: "web.account.security.signOut.failed" },
  );

  if (result.ok) return result;
  const fieldDetail = result.fieldErrors?.[0]?.detail;
  return {
    ok: false,
    code: result.code,
    detail: fieldDetail ?? result.detail,
    messageKey: fieldDetail ? undefined : (refusalKey ?? result.messageKey),
  };
}

export async function changePasswordAction(raw: {
  viewerId: string;
  idempotencyKey: string;
  returnPath: string;
  password: string;
  outcomeUnconfirmed?: boolean;
}): Promise<ChangePasswordActionResult> {
  const parsed = changePasswordInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.security.password.checkInput",
    };
  }
  const { viewerId, idempotencyKey, returnPath, password, outcomeUnconfirmed } =
    parsed.data;
  let refusalKey: WebMessageKey | undefined;
  const storeMode = { hosted: false };
  const result = await answerAction(
    async (): Promise<
      | { done: z.output<typeof changePassword.answer> }
      | { refused: WebApiError }
    > => {
      const viewer = await getAcceptedViewer();
      if (!viewer) {
        if (await isDeletedSignIn())
          redirect(webAddress(host.bases, routePath("account_deleted")).href);
        return { refused: new WebApiError(401, "session.ended", "problem") };
      }
      if (viewer.userId !== viewerId) {
        refusalKey = "web.account.profile.saved.viewerChanged";
        throw new WebApiError(409, "viewer.changed", "problem");
      }
      const [access, discovery, released] = await Promise.all([
        gate("settings_security"),
        readDiscovery(),
        readReleasedSurfaces(),
      ]);
      const sessionMode = discovery.capabilities.flow_modes.session_token;
      storeMode.hosted = sessionMode === "hosted";
      const supported =
        discovery.capabilities.account.includes("password") &&
        (sessionMode === "run" || sessionMode === "hosted");
      if (
        access.kind !== "open" ||
        !isReleased("sign_in_security", released) ||
        !supported
      ) {
        refusalKey = "web.account.security.password.unavailable";
        throw new WebApiError(501, "server.feature_unsupported", "problem");
      }
      try {
        const done = await call(
          changePassword,
          { password },
          { idempotencyKey, timeoutMs: getConfig().api.passwordTimeoutMs },
        );
        return { done };
      } catch (error) {
        if (
          error instanceof WebApiError &&
          (error.code === "session.fresh_sign_in_required" ||
            error.code === "session.ended" ||
            error.code === "auth.unauthorized")
        ) {
          return { refused: error };
        }
        throw error;
      }
    },
    { messageKey: "web.account.security.password.unconfirmed" },
  );

  const store = await cookies();
  const clearResume = () => {
    const cleared = clearPasswordResume(idempotencyKey);
    if (cleared) store.set(cleared);
  };
  if (!result.ok) {
    const keepForRetry =
      result.code === "unavailable" ||
      (!storeMode.hosted &&
        (result.code === "validation.failed" ||
          result.code === "password.unchanged"));
    if (!keepForRetry) clearResume();
    const errorIsRule =
      !storeMode.hosted &&
      result.code === "validation.failed" &&
      result.fieldErrors?.some(({ field }) => field === "password") === true &&
      Array.from(password.normalize("NFKC")).length < 12;
    return {
      ok: false,
      code: result.code,
      detail: result.fieldErrors?.[0]?.detail ?? result.detail,
      messageKey: refusalKey ?? result.messageKey,
      ...(errorIsRule && { errorIsRule: true }),
    };
  }
  if ("done" in result.value) {
    clearResume();
    return { ok: true, value: result.value.done };
  }
  if (result.value.refused.code !== "session.fresh_sign_in_required") {
    clearResume();
    redirect(
      passwordRefusalAddress(
        host.bases,
        await inPageNamespace(returnPath),
        outcomeUnconfirmed === true,
      ).href,
      RedirectType.replace,
    );
  }
  const challenge = freshChallengeCookie(result.value.refused);
  if (challenge) store.set(challenge);
  const resume = passwordResumeCookie(viewerId, idempotencyKey);
  if (resume) store.set(resume);
  return {
    ok: false,
    code: "session.fresh_sign_in_required",
    detail: result.value.refused.detail,
    held: { key: idempotencyKey },
  };
}

export async function deleteAccountAction(raw: {
  viewerId: string;
  idempotencyKey: string;
  returnPath: string;
  confirm: string;
}): Promise<DeleteAccountActionResult> {
  const parsed = deleteAccountInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      detail: "Check your confirmation and try again.",
      messageKey: "web.account.profile.delete.checkInput",
    };
  }
  const { viewerId, idempotencyKey, returnPath, confirm } = parsed.data;
  const route =
    returnPath === routePath("settings")
      ? "settings"
      : returnPath === routePath("settings_profile")
        ? "settings_profile"
        : "step_up_link";
  let refusalKey: WebMessageKey | undefined;
  const result = await answerAction(
    async (): Promise<
      | { done: z.output<typeof deleteAccount.answer> }
      | { refused: WebApiError }
      | { featureUnsupported: string }
    > => {
      const viewer = await requireViewer(await inPageNamespace(returnPath));
      if (viewer.userId !== viewerId) {
        refusalKey = "web.account.profile.saved.viewerChanged";
        throw new WebApiError(
          409,
          "viewer.changed",
          "problem",
          "Your signed-in account changed. Reload the page to continue.",
        );
      }
      const [access, released] = await Promise.all([
        gate(route),
        readReleasedSurfaces(),
      ]);
      if (
        access.kind !== "open" ||
        !isReleased("account_deletion", released) ||
        (route === "step_up_link" && !isReleased("short_links", released))
      ) {
        return {
          featureUnsupported:
            "Account deletion isn’t available on this web host.",
        };
      }
      try {
        const done = await call(deleteAccount, { confirm }, { idempotencyKey });
        return { done };
      } catch (error) {
        if (error instanceof WebApiError) {
          if (error.code === "session.fresh_sign_in_required") {
            return { refused: error };
          }
          if (error.code === "server.feature_unsupported") {
            return {
              featureUnsupported:
                error.detail ??
                "Account deletion isn’t available on this web host.",
            };
          }
        }
        throw error;
      }
    },
    {
      detail:
        "We don’t know yet whether your account was deleted. Try again in a moment.",
      messageKey: "web.account.profile.delete.unknownOutcome",
    },
  );

  const store = await cookies();
  if (!result.ok) {
    return {
      ok: false,
      code: result.code,
      detail: result.fieldErrors?.[0]?.detail ?? result.detail,
      messageKey: refusalKey ?? result.messageKey,
    };
  }
  if ("featureUnsupported" in result.value) {
    return {
      ok: false,
      code: "server.feature_unsupported",
      detail: result.value.featureUnsupported,
      messageKey: "web.account.profile.delete.unavailable",
    };
  }
  if ("done" in result.value) {
    const session = Object.fromEntries(
      store.getAll().map(({ name, value }) => [name, value]),
    );
    const { cookies: changes } = await signOutChanges(session);
    for (const change of changes) store.set(change);
    store.set({
      name: accountDeletedCookie,
      value: viewerId,
      httpOnly: true,
      sameSite: "lax",
      path: accountDeletedCookiePath(host.bases.web),
      maxAge: getConfig().deletedNotice.lifetimeSeconds,
    });
    redirect(
      webAddress(host.bases, routePath("account_deleted")).href,
      RedirectType.replace,
    );
  }
  // Keep only the challenge in the HttpOnly cookie; the action waits in session storage.
  const challenge = freshChallengeCookie(result.value.refused);
  if (challenge) store.set(challenge);
  return {
    ok: false,
    code: "session.fresh_sign_in_required",
    detail: result.value.refused.detail,
    held: { key: idempotencyKey },
  };
}

const changeAppearanceInput = z
  .object({
    viewerId: z.string().min(1),
    idempotencyKey: z.uuidv7(),
    returnPath: z.literal(routePath("settings_appearance")),
    theme: z.enum(["light", "dark", "device"]).optional(),
    motion: z.enum(["device", "less"]).optional(),
    text: z.enum(["standard", "larger"]).optional(),
    underline_links: z.boolean().optional(),
  })
  .strict()
  .refine(
    ({ theme, motion, text, underline_links }) =>
      theme !== undefined ||
      motion !== undefined ||
      text !== undefined ||
      underline_links !== undefined,
    { error: "No appearance changes were provided." },
  );

function appearanceRefusal(status: number, code: string, key: WebMessageKey) {
  const error = new WebApiError(status, code, "problem");
  error.messageKey = key;
  return error;
}

export type LanguageActionResult = ActionResult & {
  locale: string;
  submitted: string;
  nextKey: string;
  retry?: { key: string; detected: string | undefined };
};

const languageFormInput = z.object({
  viewerId: z.string().min(1),
  idempotencyKey: z.uuidv7(),
  language: z.string(),
});

export async function changeLanguageAction(
  previous: LanguageActionResult | null,
  form: FormData,
): Promise<LanguageActionResult> {
  const locale = await getLocale();
  const parsed = languageFormInput.safeParse({
    viewerId: form.get("viewerId"),
    idempotencyKey: form.get("idempotencyKey"),
    language: form.get("language"),
  });
  const path = routePath("settings_appearance");
  const offered = configuredLocales();
  const submitted = parsed.success ? parsed.data.language : "";
  const nextKey = newIdempotencyKey();
  if (!parsed.success || (submitted !== "" && !offered.includes(submitted))) {
    return {
      ok: false,
      code: "validation.failed",
      locale,
      submitted,
      nextKey,
      messageKey: "web.account.appearance.languageInvalid",
    };
  }
  const request = await headers();
  const { viewerId, idempotencyKey: formKey } = parsed.data;
  const detected =
    submitted === ""
      ? matchedLocale(
          acceptedLanguages(request.get("accept-language")),
          offered,
        )
      : undefined;
  const idempotencyKey =
    previous?.nextKey === formKey &&
    previous.submitted === submitted &&
    previous.retry &&
    previous.retry.detected === detected
      ? previous.retry.key
      : formKey;
  const result = await answerAction(async () => {
    const viewer = await requireViewer(await inPageNamespace(path));
    if (viewer.userId !== viewerId)
      throw appearanceRefusal(
        409,
        "viewer.changed",
        "web.account.profile.saved.viewerChanged",
      );
    const access = await gate("settings_appearance");
    if (access.kind !== "open" || offered.length < 2)
      throw appearanceRefusal(
        403,
        "server.feature_unsupported",
        "web.account.appearance.languageUnavailable",
      );

    await call(
      changeAppearance,
      {
        language: submitted || null,
        language_detected: detected,
      },
      { idempotencyKey },
    );
  }, "");
  if (result.ok && !request.has("next-action")) {
    redirect(returnAddress(host.bases, await requestAddress()).href);
  }
  if (result.ok)
    return { ok: true, value: undefined, locale, submitted, nextKey };
  return {
    ok: false,
    code: result.code,
    locale,
    submitted,
    nextKey,
    ...(result.code === "unavailable" && {
      retry: { key: idempotencyKey, detected },
    }),
    messageKey: result.messageKey,
    detail: result.fieldErrors?.[0]?.detail || result.detail || undefined,
  };
}

export async function changeAppearanceAction(
  raw: Omit<
    z.input<typeof changeAppearance.input>,
    | "single_key_shortcuts"
    | "time_zone_offered"
    | "language"
    | "language_detected"
  > & {
    viewerId: string;
    idempotencyKey: string;
    returnPath: string;
  },
): Promise<AppearanceActionResult> {
  const parsed = changeAppearanceInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.appearance.checkInput",
    };
  }
  const {
    viewerId,
    idempotencyKey,
    returnPath,
    theme,
    motion,
    text,
    underline_links,
  } = parsed.data;
  let refusalKey: WebMessageKey | undefined;
  const result = await answerAction(async () => {
    const viewer = await requireViewer(await inPageNamespace(returnPath));
    if (viewer.userId !== viewerId) {
      throw appearanceRefusal(
        409,
        "viewer.changed",
        "web.account.profile.saved.viewerChanged",
      );
    }
    const access = await gate("settings_appearance");
    if (
      access.kind !== "open" ||
      !isReleased("appearance", await readReleasedSurfaces())
    ) {
      refusalKey = "web.account.appearance.unavailable";
      throw new WebApiError(501, "server.feature_unsupported", "problem");
    }
    const patch: z.input<typeof changeAppearance.input> = {};
    if (theme !== undefined) patch.theme = theme;
    if (motion !== undefined) patch.motion = motion;
    if (text !== undefined) patch.text = text;
    if (underline_links !== undefined) patch.underline_links = underline_links;
    return await call(changeAppearance, patch, { idempotencyKey });
  }, "");

  if (result.ok) return result;
  const messageKey =
    result.messageKey ??
    refusalKey ??
    (result.code === "unavailable"
      ? "web.account.appearance.saveRefused"
      : undefined);
  return {
    ok: false,
    code: result.code,
    ...(messageKey
      ? { messageKey }
      : { detail: result.fieldErrors?.[0]?.detail ?? result.detail }),
  };
}

export async function changeNotificationSettingsAction(
  raw: z.input<typeof changeNotificationSettings.input> & {
    viewerId: string;
    idempotencyKey: string;
    returnPath: string;
  },
): Promise<NotificationSettingsActionResult> {
  const parsed = changeNotificationSettingsInput.safeParse(raw);
  if (!parsed.success) {
    const hourInvalid = parsed.error.issues.some(
      (issue) => issue.path[0] === "digest" && issue.path[1] === "hour",
    );
    return {
      ok: false,
      code: "validation.failed",
      messageKey: hourInvalid
        ? "web.account.notifications.pickHour"
        : "web.account.notifications.checkInput",
    };
  }
  const { viewerId, idempotencyKey, returnPath, waiting_on_you, digest } =
    parsed.data;
  let refusalKey: WebMessageKey | undefined;
  const result = await answerAction(async () => {
    const viewer = await requireViewer(await inPageNamespace(returnPath));
    if (viewer.userId !== viewerId) {
      refusalKey = "web.account.profile.saved.viewerChanged";
      throw new WebApiError(409, "viewer.changed", "problem");
    }
    const [access, discovery] = await Promise.all([
      gate("settings_notifications"),
      readDiscovery(),
    ]);
    if (access.kind !== "open") {
      refusalKey = "web.account.notifications.unavailable";
      throw new WebApiError(501, "server.feature_unsupported", "problem");
    }
    if (!emailOffered(discovery.capabilities)) {
      refusalKey = "web.account.notifications.emailUnsupported";
      throw new WebApiError(501, "server.feature_unsupported", "problem");
    }
    const patch: z.input<typeof changeNotificationSettings.input> = {};
    if (waiting_on_you !== undefined) patch.waiting_on_you = waiting_on_you;
    if (digest !== undefined) {
      const digestPatch: NonNullable<typeof patch.digest> = {};
      if (digest.frequency !== undefined) {
        digestPatch.frequency = digest.frequency;
      }
      if (digest.hour !== undefined) digestPatch.hour = digest.hour;
      if (digest.skip_quiet_days !== undefined) {
        digestPatch.skip_quiet_days = digest.skip_quiet_days;
      }
      if (Object.keys(digestPatch).length > 0) patch.digest = digestPatch;
    }
    return await call(changeNotificationSettings, patch, { idempotencyKey });
  }, "");

  if (result.ok) return result;
  if (result.code === "unavailable")
    return {
      ok: false,
      code: result.code,
      ...(refusalKey ? { messageKey: refusalKey } : {}),
    };
  const fieldDetail = result.fieldErrors?.[0]?.detail;
  return {
    ok: false,
    code: result.code,
    messageKey: fieldDetail ? undefined : (refusalKey ?? result.messageKey),
    detail: fieldDetail ?? result.detail,
  };
}
