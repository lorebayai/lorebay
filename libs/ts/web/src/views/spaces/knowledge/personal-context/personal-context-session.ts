"use client";

import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import type { ActionResult } from "../../../../shell/action-result";
import type {
  PersonalContextDocument,
  PersonalContextSource,
} from "./personal-context-model";

type Action = "save" | "preview-delete" | "delete";

type Outcome = WriteOutcome & { retry?: () => void };

function isOver({ signal }: AbortController) {
  return signal.aborted;
}

/** Holds one opening's private text. Unmounting or ending it ignores every late answer. */
export function usePersonalContextSession(source: PersonalContextSource) {
  const opening = useRef<AbortController>(undefined);
  const busy = useRef(false);
  const [document, setDocument] = useState<PersonalContextDocument>();
  const [readFailure, setReadFailure] = useState<WriteOutcome>();
  const [pending, setPending] = useState<Action>();
  const [outcome, setOutcome] = useState<Outcome>();

  async function fetchDocument({ signal }: AbortController) {
    return source.read(signal).catch(() => undefined);
  }

  function show(result: Awaited<ReturnType<typeof fetchDocument>>) {
    setDocument(result?.ok ? result.value : undefined);
    setReadFailure(
      result?.ok ? undefined : { kind: "failed", message: result?.detail },
    );
  }

  async function read() {
    const current = opening.current;
    if (!current || isOver(current)) return;
    const result = await fetchDocument(current);
    if (!isOver(current)) show(result);
  }

  const readFirst = useEffectEvent(read);
  useEffect(() => {
    const controller = new AbortController();
    opening.current = controller;
    void readFirst();
    return () => {
      controller.abort();
    };
  }, []);

  async function run<T>(
    action: Action,
    call: () => Promise<ActionResult<T>>,
    done: (value: T) => void,
  ) {
    const current = opening.current;
    if (!current || isOver(current) || busy.current) return;
    busy.current = true;
    setPending(action);
    setOutcome(undefined);
    try {
      const result = await call().catch(() => undefined);
      if (isOver(current)) return;
      if (
        result?.ok
          ? action !== "preview-delete"
          : result?.code === "knowledge.context_changed"
      ) {
        // One render takes the fresh text and the next step together.
        const fresh = await fetchDocument(current);
        if (isOver(current)) return;
        show(fresh);
      }
      busy.current = false;
      setPending(undefined);
      if (result?.ok) done(result.value);
      else if (result) setOutcome({ kind: "refused", message: result.detail });
      else
        setOutcome({
          kind: "failed",
          message: "No answer came back.",
          retry: () => void run(action, call, done),
        });
    } finally {
      busy.current = false;
    }
  }

  return {
    document,
    readFailure,
    pending,
    outcome,
    run,
    readAgain: () => {
      const current = opening.current;
      if (!current || isOver(current) || busy.current) return;
      setReadFailure(undefined);
      void read();
    },
    clearOutcome: () => {
      setOutcome(undefined);
    },
    end: () => {
      opening.current?.abort();
    },
  };
}

export type PersonalContextSession = ReturnType<
  typeof usePersonalContextSession
>;
