import "server-only";

import { host } from "@host";
import { cookies, headers } from "next/headers";
import { redirect, RedirectType } from "next/navigation";
import { z } from "zod";

import { adoptSetupLanguage } from "../../server/auth";
import { WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { clearFreshChallenge } from "../../server/fresh-challenge";
import { languageCookie } from "../../server/locale";
import { requireViewer } from "../../server/session";
import { cookieChange } from "../../server/session-cookie";
import { signInLanguages } from "../../server/sign-in-languages";
import { validation } from "../../views/account/accounts/sign-up/account-validation";
import { entryAddress } from "../auth/account-entry";
import {
  authAccess,
  formFields,
  formText,
  localAuthAction,
  opaqueCode,
  readAuthPreamble,
  readCookies,
  refused,
  signedInAddress,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

type Setup = { kind: "set_up"; secret: string; uri: string };
type Codes = { kind: "backup_codes"; codes: readonly string[] };
export type SecondStepResult = AuthState<AuthFlow | Setup | Codes> & {
  setup?: Setup;
};

const verification = z.object({
  code: opaqueCode,
  method: z.enum(["authenticator", "backup"]),
});
const setupInput = z.discriminatedUnion("intent", [
  z.object({ intent: z.literal("start") }),
  z.object({ intent: z.literal("finish"), code: opaqueCode }),
]);

// An action and the page render after it share request headers; a followed redirect has its own.
const codeAnswers = new WeakSet<object>();

export async function answeredWithBackupCodes() {
  return codeAnswers.has(await headers());
}

export async function secondStepAction(
  viewerId: string,
  next: string | undefined,
  previous: SecondStepResult | null,
  form: FormData,
): Promise<SecondStepResult> {
  "use server";
  const setup =
    previous?.ok && previous.value.kind === "set_up"
      ? previous.value
      : previous?.setup;
  const allowed = await readAuthPreamble(async () => {
    if (!(await authAccess("second_step", true))) return false;
    const page = entryAddress("second_step", next);
    if ((await requireViewer(page)).userId !== viewerId)
      redirect(page, RedirectType.replace);
    return (await readDiscovery()).capabilities.account.includes("second_step");
  });
  if (!allowed) return { ok: false, code: "unavailable", setup };

  if (formText(form, "intent") === "verify") {
    const input = verification.safeParse(formFields(form, ["code", "method"]));
    if (!input.success)
      return {
        ok: false,
        code: "validation.failed",
        messageKey: validation.codeMissing,
      };
    return localAuthAction(
      async () => {
        const answer = await host.auth.verifySecondStep({
          code: input.data.code,
          backup: input.data.method === "backup",
          next,
        });
        if (answer.kind !== "signed_in") return answer;
        const merged: Record<string, string> = {
          ...(await readCookies()),
          ...Object.fromEntries(
            answer.changes.cookies
              .filter(({ value }) => value !== "")
              .map(({ name, value }) => [name, value]),
          ),
        };
        const session = await host.session.read(merged);
        const keepLanguage = await adoptSetupLanguage(
          session.kind === "signed_in" ? session.accessToken : undefined,
          await signInLanguages(),
        );
        return { ...answer, ...(keepLanguage && { keepLanguage: true }) };
      },
      { device: true, keepSession: true, signedInNext: next },
    );
  }

  const input = setupInput.safeParse(formFields(form, ["intent", "code"]));
  if (!input.success)
    return {
      ok: false,
      code: "validation.failed",
      messageKey: validation.codeMissing,
      setup,
    };

  let answer;
  try {
    answer = await host.auth.setUpSecondStep(
      input.data.intent === "start"
        ? { step: "start" }
        : { code: input.data.code },
    );
  } catch (error) {
    // The session lost its admission to the setup, so the page asks again what to draw.
    if (
      error instanceof WebApiError &&
      error.code === "session.second_step_required"
    )
      redirect(entryAddress("second_step", next), RedirectType.replace);
    return { ...refused(error), setup };
  }
  switch (answer.kind) {
    case "refused":
      return { ok: false, code: answer.code, detail: answer.sentence, setup };
    case "set_up":
      return {
        ok: true,
        value: { kind: "set_up", secret: answer.secret, uri: answer.uri },
      };
    case "done": {
      const store = await cookies();
      const session = await host.session.read(await readCookies());
      const keepLanguage = await adoptSetupLanguage(
        session.kind === "signed_in" ? session.accessToken : undefined,
        await signInLanguages(),
      );
      store.set(clearFreshChallenge());
      if (!keepLanguage) store.set(cookieChange(languageCookie, "", 0));
      if (answer.backupCodes?.length) {
        codeAnswers.add(await headers());
        return {
          ok: true,
          value: { kind: "backup_codes", codes: answer.backupCodes },
        };
      }
      redirect((await signedInAddress(next)).href, RedirectType.replace);
    }
  }
}
