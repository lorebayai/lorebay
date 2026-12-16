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

/** Answers a story's cancel: never, or with a refusal after a moment. */
export function useServedCancel(state: string) {
  const outcome = servedCancels[state];
  const [answer, setAnswer] = useState<"pending" | "refused">();
  const answering = answer === "pending" && outcome === "refused";
  useEffect(() => {
    if (!answering) return;
    const timer = setTimeout(() => {
      setAnswer("refused");
    }, answerDelay);
    return () => {
      clearTimeout(timer);
    };
  }, [answering]);
  return (
    outcome && {
      pending: answer === "pending",
      error: answer === "refused" ? "This task already ended." : undefined,
      send: () => {
        setAnswer("pending");
      },
      reset: () => {
        setAnswer(undefined);
      },
    }
  );
}
