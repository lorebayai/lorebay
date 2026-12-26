"use server";

import { isReleased } from "../../capabilities";
import type { WebMessageKey } from "../../../messages";
import { readReleasedSurfaces } from "../../server/discovery";
import { unsubscribe, unsubscribeToken } from "../../server/unsubscribe";
import { WebApiError } from "../../server/caller";

export type UnsubscribeState =
  | { screen: "kept" | "off" | "invalid" }
  | { screen: "confirm" | "kept"; messageKey: WebMessageKey };

export async function keepEmailSettings(): Promise<UnsubscribeState> {
  return (await canUseUnsubscribe())
    ? { screen: "kept" }
    : {
        screen: "confirm",
        messageKey: "web.account.unsubscribe.loadFailed",
      };
}

export async function unsubscribeAction(
  token: string,
  screen: "confirm" | "kept",
): Promise<UnsubscribeState> {
  const unavailable: UnsubscribeState = {
    screen,
    messageKey: "web.account.unsubscribe.changeFailed",
  };
  if (!unsubscribeToken.safeParse(token).success) return { screen: "invalid" };

  if (!(await canUseUnsubscribe())) return unavailable;

  const outcome = await unsubscribe(token);
  if (outcome === "done") return { screen: "off" };
  if (outcome === "invalid") return { screen: "invalid" };
  return unavailable;
}

async function canUseUnsubscribe() {
  try {
    return isReleased("unsubscribe", await readReleasedSurfaces());
  } catch (error) {
    if (
      error instanceof WebApiError &&
      (error.kind !== "problem" || error.status >= 500)
    )
      return false;
    throw error;
  }
}
