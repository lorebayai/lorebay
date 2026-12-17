import { useEffect, useState, type Dispatch, type SetStateAction } from "react";
import type { TaskPageViewProps } from "../views/spaces/tasks/task-page/task-page-view";
import { servedCancels, servedOutlines } from "./task-served";

const answerDelay = 1_000;

/** Reads a story's later checkpoints. A page fails while the browser is offline. */
export function useServedOutline(
  state: string,
  setChapter: Dispatch<SetStateAction<number | undefined>>,
):
  | {
      history: TaskPageViewProps["content"]["history"];
      historyPage: TaskPageViewProps["historyPage"];
    }
  | undefined {
  const outline = servedOutlines[state];
  const [loaded, setLoaded] = useState(outline?.loaded ?? 0);
  const [status, setStatus] = useState<"idle" | "loading" | "failed">(
    outline?.start ?? "idle",
  );
  const reading = status === "loading" && outline?.start !== "loading";
  useEffect(() => {
    if (!reading || !outline) return;
    const timer = setTimeout(() => {
      if (!navigator.onLine) {
        setStatus("failed");
        return;
      }
      const last = outline.chapters[loaded - 1]?.number;
      const next = outline.chapters[loaded]?.number;
      setLoaded(outline.chapters.length);
      setStatus("idle");
      setChapter((current) => (current === last ? next : current));
    }, answerDelay);
    return () => {
      clearTimeout(timer);
    };
  }, [reading, outline, loaded, setChapter]);
  if (!outline) return undefined;
  return {
    history: outline.chapters.slice(0, loaded),
    historyPage: {
      total: outline.chapters.length,
      hasMore: loaded < outline.chapters.length,
      loading: status === "loading",
      error:
        status === "failed" ? "Couldn’t load more checkpoints." : undefined,
      onMore: () => {
        setStatus("loading");
      },
    },
  };
}

/** Answers each press of a story's cancel after a moment, until its answers run out. */
export function useServedCancel(state: string) {
  const answers = servedCancels[state];
  const [sent, setSent] = useState(0);
  const [answered, setAnswered] = useState(0);
  const pending = sent > answered;
  const answering = pending && answers?.[answered] !== undefined;
  useEffect(() => {
    if (!answering) return;
    const timer = setTimeout(() => {
      setAnswered(sent);
    }, answerDelay);
    return () => {
      clearTimeout(timer);
    };
  }, [answering, sent]);
  const answer = answers?.[answered - 1];
  const previous = answered > 1 ? answers?.[answered - 2] : undefined;
  const preview =
    answer?.preview ?? (answer?.refused ? previous?.preview : undefined);
  const error = answer?.error;
  const refused = answer?.refused;
  return (
    answers && {
      pending,
      preview,
      error,
      refused,
      send: () => {
        setSent(answered + 1);
      },
      reset: () => {
        setSent(0);
        setAnswered(0);
      },
    }
  );
}
