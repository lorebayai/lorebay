/** Made-up values the fixture's account store takes and shows. */
export const secondStepFixture = {
  code: "246810",
  backupCode: "rowan-7q2m",
  setupKey: "JBSWY3DPEHPK3PXPMFRGGZDFMZTWQ2LK",
  codes: Array.from({ length: 10 }, (_, index) => `4f7k-2m9${String(index)}`),
  newCodes: Array.from(
    { length: 10 },
    (_, index) => `8d3h-7c1${String(index)}`,
  ),
  refusal: "That code didn’t work. Enter the newest code from your app.",
  lockedRefusal: "Too many wrong codes.",
};

/** `on` holds the session until a code, `backup` until a new authenticator. */
export type SecondStep = "off" | "on" | "backup" | "passed";

/** Answers one `WebAuth` call, and gives the second step as it leaves it. */
export function answerSecondStep(
  step: SecondStep,
  input: { call: string; code?: string; backup?: boolean; next?: string },
  web: string,
  lock?: { retryAt?: string },
  backupCodesOffered = true,
): { step: SecondStep; answer: unknown } {
  const state = (current: SecondStep) => ({
    onSince: current === "off" ? null : "2026-11-19T12:00:00Z",
    waitingForAuthenticator: current === "backup",
    backupCodesLeft: backupCodesOffered ? 10 : 0,
    backupCodesOffered,
    requiredBy: [],
  });
  const done = (current: SecondStep, backupCodes?: readonly string[]) => ({
    step: current,
    answer: { kind: "done", backupCodes, state: state(current) },
  });
  const refused = {
    step,
    answer: {
      kind: "refused",
      code: "second_step.code_refused",
      sentence: secondStepFixture.refusal,
      ...(input.call !== "verify" && { reason: "wrong_code" }),
    },
  };
  if (
    lock &&
    (input.call === "start" ||
      input.call === "finish" ||
      input.call === "new" ||
      input.call === "off" ||
      input.call === "verify")
  ) {
    return {
      step,
      answer: {
        kind: "refused",
        code: input.call === "verify" ? "sign_in.locked" : "second_step.locked",
        sentence: secondStepFixture.lockedRefusal,
        ...(input.call !== "verify" && { reason: "too_many_codes" }),
        ...(lock.retryAt !== undefined && { retryAt: lock.retryAt }),
      },
    };
  }
  switch (input.call) {
    case "resume":
      return {
        step,
        answer:
          step === "passed" ? "next" : step === "backup" ? "setup" : "code",
      };
    case "read":
      return { step, answer: state(step) };
    case "start":
      return {
        step,
        answer: {
          kind: "set_up",
          secret: secondStepFixture.setupKey,
          backupCodesOffered,
          uri: `otpauth://totp/Lorebay:elena?secret=${secondStepFixture.setupKey}&issuer=Lorebay`,
        },
      };
  }
  if (input.backup) {
    if (input.code !== secondStepFixture.backupCode) return refused;
    const address = new URL(web + "/sign-in/second-step");
    if (input.next !== undefined) address.searchParams.set("next", input.next);
    return {
      step: step === "passed" ? step : "backup",
      answer: {
        kind: "next_page",
        page: "second_step",
        address: address.href,
      },
    };
  }
  if (input.code !== secondStepFixture.code) return refused;
  switch (input.call) {
    case "verify":
      return {
        step: "passed",
        answer: {
          kind: "signed_in",
          changes: { cookies: [], headers: {} },
          next: "/",
        },
      };
    case "finish":
      return done(
        step === "backup" ? "passed" : "on",
        backupCodesOffered ? secondStepFixture.codes : undefined,
      );
    case "new":
      return done(step, secondStepFixture.newCodes);
    default:
      return done("off");
  }
}
