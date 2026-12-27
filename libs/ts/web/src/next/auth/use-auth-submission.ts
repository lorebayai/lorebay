"use client";

import { useActionState, useEffect, useLayoutEffect, useRef } from "react";
import type { SubmitEvent } from "react";

import type { AuthState } from "./auth-action";
import { challengeDocumentPending } from "./challenge-document";

export function useAuthSubmission<State extends AuthState<unknown, unknown>>(
  action: (previous: State | null, form: FormData) => Promise<State>,
  options: { stripCode?: boolean } = {},
) {
  const [result, formAction, pending] = useActionState(action, null);
  const accepted = useRef(false);
  const { stripCode } = options;

  useLayoutEffect(() => {
    // A cookie-changing action can write the original route back into browser history.
    if (stripCode && !pending) stripCodeFromAddress();
  }, [pending, result, stripCode]);

  useEffect(() => {
    if (!pending) accepted.current = false;
  }, [pending, result]);

  function onSubmit(event: SubmitEvent<HTMLFormElement>) {
    if (accepted.current || pending) event.preventDefault();
    else accepted.current = true;
  }

  return { result, formAction, pending, onSubmit };
}

export function stripCodeFromAddress() {
  // A soft entry still needs its code for the challenge document's GET.
  if (challengeDocumentPending()) return;
  const url = new URL(window.location.href);
  const secrets = ["code", "email"];
  if (!secrets.some((name) => url.searchParams.has(name))) return;
  url.search = url.search
    .slice(1)
    .split("&")
    .filter((pair) => {
      const query = new URLSearchParams(pair);
      return !secrets.some((name) => query.has(name));
    })
    .join("&");
  window.history.replaceState(window.history.state, "", url);
}

export function useStripCode() {
  useEffect(stripCodeFromAddress, []);
}
