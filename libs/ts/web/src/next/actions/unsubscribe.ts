"use server";

import { gate } from "../../server/gate";
import { AccountStoreUnreachable } from "../../server/session";
import { unsubscribe, unsubscribeToken } from "../../server/unsubscribe";
import { WebApiError } from "../../server/caller";

export type UnsubscribeState =
  | { screen: "kept" | "off" | "invalid" }
  | { screen: "confirm" | "kept"; detail: string };

export async function keepEmailSettings(): Promise<UnsubscribeState> {
  await gate("unsubscribe");
  return { screen: "kept" };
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

  try {
    if ((await gate("unsubscribe")).kind !== "open") return unavailable;
  } catch (error) {
    if (
      error instanceof AccountStoreUnreachable ||
      (error instanceof WebApiError &&
        (error.kind !== "problem" || error.status >= 500))
    )
      return unavailable;
    throw error;
  }

  const outcome = await unsubscribe(token);
  if (outcome === "done") return { screen: "off" };
  if (outcome === "invalid") return { screen: "invalid" };
  return unavailable;
}
