"use client";

import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import {
  droppedWrite,
  isDroppedConnection,
  refusalText,
} from "../../../../shell/action-result";
import type {
  PersonalContextDocument,
  PersonalContextResult,
  PersonalContextSource,
} from "./personal-context-model";

type Action =
  | "save"
  | "preview-delete"
  | "delete"
  | "approve"
  | "decline"
  | "preview-share"
  | "share";

type Outcome = WriteOutcome & {
  retry?: () => void;
  readAgain?: boolean;
  fields?: Partial<Record<"path" | "summary", string>>;
};

function isOver({ signal }: AbortController) {
  return signal.aborted;
}

/** Holds one opening's private text. Unmounting or ending it ignores every late answer. */
export function usePersonalContextSession(source: PersonalContextSource) {
  const t = useTranslations();
  const opening = useRef<AbortController>(undefined);
  const busy = useRef(false);
  const [document, setDocument] = useState<PersonalContextDocument>();
  const [readFailure, setReadFailure] = useState<WriteOutcome>();
  const [pending, setPending] = useState<Action>();
  const [outcome, setOutcome] = useState<Outcome>();
  const [shareUncertain, setShareUncertain] = useState(false);

  async function fetchDocument({ signal }: AbortController) {
    return source.read(signal).catch(() => undefined);
  }

  function show(result: Awaited<ReturnType<typeof fetchDocument>>) {
    setDocument(result?.ok ? result.value : undefined);
    setReadFailure(
      result?.ok
        ? undefined
        : {
            kind: "failed",
            message: result ? refusalText(t, result) : undefined,
          },
    );
  }

  async function read(resuming = false) {
    const current = opening.current;
    if (!current || isOver(current)) return;
    const result = await fetchDocument(current);
    if (isOver(current)) return;
    if (resuming && !busy.current) setPending(undefined);
    show(result);
  }

  const readFirst = useEffectEvent(() => void read(true));
  useEffect(() => {
    const controller = new AbortController();
    opening.current = controller;
    busy.current = false;
    readFirst();
    return () => {
      controller.abort();
    };
  }, []);

  async function run<T>(
    action: Action,
    call: () => Promise<PersonalContextResult<T>>,
    done: (value: T) => void,
  ) {
    const current = opening.current;
    if (!current || isOver(current) || busy.current) return;
    busy.current = true;
    setPending(action);
    setOutcome(undefined);
    try {
      let result: Awaited<ReturnType<typeof call>> | undefined;
      let dropped = false;
      try {
        result = await call();
      } catch (error) {
        dropped = isDroppedConnection(error);
      }
      if (isOver(current)) return;
      const keepsText =
        action === "preview-delete" ||
        action === "preview-share" ||
        action === "share";
      const outdated =
        result != null &&
        !result.ok &&
        (result.code === "knowledge.context_changed" ||
          ((action === "approve" || action === "decline") &&
            result.code === "not_found.generic"));
      if (result?.ok ? !keepsText : outdated) {
        // One render takes the fresh text and the next step together.
        const fresh = await fetchDocument(current);
        if (isOver(current)) return;
        show(fresh);
      }
      busy.current = false;
      setPending(undefined);
      if (result?.ok) done(result.value);
      else if (result)
        setOutcome({
          kind: "refused",
          message: refusalText(t, result),
          readAgain: result.code === "knowledge.context_changed" || undefined,
          fields: result.fields,
        });
      // The source keeps a dropped write's idempotency key, so sharing again is safe.
      else if (action === "share" && !dropped) {
        setShareUncertain(true);
        setOutcome({
          kind: "unknown",
          message: t("web.library.personalContext.shareUncertain"),
        });
      } else if (dropped) {
        const answer = droppedWrite();
        setOutcome({
          kind: answer.kind === "unknown" ? "unknown" : "failed",
          message: refusalText(t, answer) ?? answer.message,
          retry: () => void run(action, call, done),
        });
      } else
        setOutcome({
          kind: "failed",
          message: t("web.library.personalContext.noAnswer"),
          retry: () => void run(action, call, done),
        });
    } finally {
      if (opening.current === current) busy.current = false;
    }
  }

  return {
    document,
    readFailure,
    pending,
    outcome,
    shareUncertain,
    run,
    checkAgain: () => {
      const current = opening.current;
      if (!current || isOver(current) || busy.current) return;
      void read();
    },
    readAgain: () => {
      const current = opening.current;
      if (!current || isOver(current) || busy.current) return;
      setOutcome(undefined);
      setReadFailure(undefined);
      void read();
    },
    reload: () => {
      const current = opening.current;
      if (!current || isOver(current) || busy.current) return;
      setOutcome(undefined);
      setReadFailure(undefined);
      setShareUncertain(false);
      setDocument(undefined);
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
