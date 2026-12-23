import "server-only";
import { getConfig, ossAuth, type WebAuth } from "@lorebay/web/server";

/** Sends one of the account store's calls to the fixture backend, which holds the second step. */
async function ask<Answer>(call: string, input?: object): Promise<Answer> {
  const response = await fetch(
    new URL("/v1/fixture/second-step", getConfig().api.url),
    { method: "POST", body: JSON.stringify({ call, ...input }) },
  );
  return (await response.json()) as Answer;
}

type State = Awaited<ReturnType<WebAuth["readSecondStep"]>>;

export const secondStepAuth: WebAuth = {
  ...ossAuth,
  resumeSecondStep: () => ask("resume"),
  verifySecondStep: (code) => ask("verify", code),
  async readSecondStep() {
    const state = await ask<State>("read");
    return { ...state, onSince: state.onSince && new Date(state.onSince) };
  },
  setUpSecondStep: (step) =>
    ask("code" in step ? "finish" : "start", "code" in step ? step : undefined),
  newBackupCodes: (code) => ask("new", code),
  turnOffSecondStep: (code) => ask("off", code),
};
