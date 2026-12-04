"use client";

import { useActionState, useEffect, useRef } from "react";
import type { SubmitEvent } from "react";

import type { AuthState } from "./auth-action";

export function useAuthSubmission<State extends AuthState<unknown, unknown>>(
  action: (previous: State | null, form: FormData) => Promise<State>,
) {
  const [result, formAction, pending] = useActionState(action, null);
  const accepted = useRef(false);

  useEffect(() => {
    if (!pending) accepted.current = false;
  }, [pending, result]);

  function onSubmit(event: SubmitEvent<HTMLFormElement>) {
    if (accepted.current || pending) event.preventDefault();
    else accepted.current = true;
  }

  return { result, formAction, pending, onSubmit };
}

export function useStripCode() {
  useEffect(() => {
    const url = new URL(window.location.href);
    if (!url.searchParams.has("code")) return;
    url.search = url.search
      .slice(1)
      .split("&")
      .filter((pair) => !new URLSearchParams(pair).has("code"))
      .join("&");
    window.history.replaceState(window.history.state, "", url);
  }, []);
}
