import { z } from "zod";
import { scalarLength } from "@lorebay/ui/format";

import type { PasswordRule } from "../../../../host";
import type { WebMessageKey } from "../../../../../messages";

/** Kept for story fixtures only; pages word the rule from the catalog or `Host.passwordRule`. */
export const passwordRule = "Use at least 12 characters.";

export const validation = {
  passwordRule: "web.account.validation.passwordRule",
  passwordTooLong: "web.account.validation.passwordTooLong",
  usernameRule: "web.account.validation.usernameRule",
  emailMissing: "web.account.validation.emailMissing",
  emailInvalid: "web.account.validation.emailInvalid",
  loginMissing: "web.account.validation.loginMissing",
  passwordMissing: "web.account.validation.passwordMissing",
  setupPasswordEmpty: "web.account.validation.setupPasswordEmpty",
  setupPasswordInvalid: "web.account.validation.setupPasswordInvalid",
  nameMissing: "web.account.validation.nameMissing",
  nameLength: "web.account.validation.nameLength",
  usernameMissing: "web.account.validation.usernameMissing",
  codeMissing: "web.account.validation.codeMissing",
  timeZoneInvalid: "web.account.validation.timeZoneInvalid",
  retry: "web.account.validation.retry",
  securityCheck: "web.account.validation.securityCheck",
  passwordMismatch: "web.account.newPassword.mismatch",
} as const satisfies Record<string, WebMessageKey>;

export type FieldRefusal = {
  messageKey?: WebMessageKey;
  detail?: string;
  /** True when the refusal repeats the field's rule hint without comparing translated text. */
  isRule?: boolean;
};

const validationKeys = new Map<string, WebMessageKey>(
  Object.values(validation).map((key) => [key, key]),
);

export function fieldRefusal(message: string, isRule = false): FieldRefusal {
  const messageKey = validationKeys.get(message);
  if (messageKey) {
    return {
      messageKey,
      ...(isRule || messageKey === validation.passwordRule
        ? { isRule: true }
        : undefined),
    };
  }
  return { detail: message, ...(isRule ? { isRule: true } : undefined) };
}

export const emailInput = z
  .string()
  .trim()
  .min(1, validation.emailMissing)
  .pipe(
    z.email({
      pattern: /^[^\s@]+@[^\s@]+\.[^\s@]+$/,
      error: validation.emailInvalid,
    }),
  );

export const signInInput = z.object({
  login: z.string().trim().min(1, validation.loginMissing),
  password: z.string().min(1, validation.passwordMissing),
});

export const newPasswordInput = z
  .string()
  .refine((value) => scalarLength(value) >= 12, validation.passwordRule)
  .refine((value) => scalarLength(value) <= 128, validation.passwordTooLong);

export const signUpInput = z.object({
  name: z.string().trim().min(1, validation.nameMissing),
  email: emailInput,
  password: newPasswordInput,
});

/** The account store's password rule is its own: no normalizing or trimming. */
export function hostedPassword(rule?: PasswordRule) {
  const password = z.string().min(1, validation.passwordMissing);
  if (!rule) return password;
  const { tooLong } = rule;
  const long = password.superRefine((value, context) => {
    if (scalarLength(value) < rule.minLength) {
      context.addIssue({
        code: "custom",
        message: rule.sentence,
        params: { isRule: true },
      });
    }
  });
  return tooLong
    ? long.refine(
        (value) => new TextEncoder().encode(value).length <= tooLong.maxBytes,
        tooLong.sentence,
      )
    : long;
}

export function newAccountInput(rule?: PasswordRule) {
  return z.object({
    name: signUpInput.shape.name.refine(
      (value) => scalarLength(value) <= 100,
      validation.nameLength,
    ),
    password: hostedPassword(rule),
  });
}
