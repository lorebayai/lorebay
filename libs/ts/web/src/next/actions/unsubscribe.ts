"use server";

import { gate } from "../../server/gate";
import { AccountStoreUnreachable } from "../../server/session";
import { unsubscribe, unsubscribeToken } from "../../server/unsubscribe";
import { WebApiError } from "../../server/caller";

export type UnsubscribeState =
  | { screen: "kept" | "off" | "invalid" }
  | { screen: "confirm" | "kept"; detail: string };

export async function keepEmailSettings(): Promise<UnsubscribeState> {
  return (await canUseUnsubscribe())
    ? { screen: "kept" }
    : {
        screen: "confirm",
        detail: "Lorebay couldn't load this page. Try again.",
      };
}

export async function unsubscribeAction(
  token: string,
  screen: "confirm" | "kept",
): Promise<UnsubscribeState> {
  const unavailable = {
    screen,
    detail: "Lorebay couldn't change your email settings. Try again.",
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
    return (await gate("unsubscribe")).kind === "open";
  } catch (error) {
    if (
      error instanceof AccountStoreUnreachable ||
      (error instanceof WebApiError &&
        (error.kind !== "problem" || error.status >= 500))
    )
      return false;
    throw error;
  }
}
