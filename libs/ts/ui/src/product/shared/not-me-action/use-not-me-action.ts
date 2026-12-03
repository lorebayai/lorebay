import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

export const undoDuration = 10_000;
export const previewRemaining = 6_000;

export type NotMeInitialState = "recorded" | "undo-preview" | "reopened";
type Action = "take-back" | "undo";
type State = "recorded" | "taken-back" | "reopened";

export function useNotMeAction(
  initialState: NotMeInitialState,
  onTakeBack: () => void | Promise<void>,
  onUndo: () => void | Promise<void>,
) {
  const [state, setState] = useState<State>(
    initialState === "undo-preview" ? "taken-back" : initialState,
  );
  const [deadline, setDeadline] = useState<number>();
  const [remaining, setRemaining] = useState(
    initialState === "undo-preview" ? previewRemaining : undoDuration,
  );
  const [pending, setPending] = useState<Action>();
  const [error, setError] = useState<Action>();
  const operation = useRef<{ action: Action } | undefined>(undefined);
  const undoButton = useRef<HTMLButtonElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const reopened = useRef<HTMLDivElement>(null);
  const focusTarget = useRef<State | undefined>(undefined);

  useLayoutEffect(() => {
    return () => {
      operation.current = undefined;
    };
  }, []);

  useLayoutEffect(() => {
    if (focusTarget.current !== state) return;
    focusTarget.current = undefined;
    const target =
      state === "taken-back"
        ? undoButton.current
        : state === "reopened"
          ? reopened.current
          : trigger.current;
    target?.focus({ preventScroll: true });
  }, [state]);

  function showUndo() {
    if (trigger.current?.contains(document.activeElement)) {
      focusTarget.current = "taken-back";
    }
    setRemaining(undoDuration);
    setDeadline(performance.now() + undoDuration);
    setState("taken-back");
  }

  function showReopened() {
    if (undoButton.current?.contains(document.activeElement)) {
      focusTarget.current = "reopened";
    }
    setDeadline(undefined);
    setState("reopened");
  }

  const tick = useEffectEvent((end: number) => {
    const left = Math.max(0, end - performance.now());
    setRemaining(left);
    if (left === 0 && operation.current?.action !== "undo") showReopened();
    return left;
  });

  useEffect(() => {
    if (deadline === undefined) return;
    let timer: ReturnType<typeof setTimeout>;

    function update(end: number) {
      const left = tick(end);
      if (left > 0) {
        timer = setTimeout(update, left % 1_000 || 1_000, end);
      }
    }

    update(deadline);
    return () => {
      clearTimeout(timer);
    };
  }, [deadline, pending]);

  async function run(action: Action) {
    if (operation.current) return false;
    const token = { action };
    operation.current = token;
    setPending(action);
    setError(undefined);

    try {
      await (action === "take-back" ? onTakeBack() : onUndo());
      return operation.current === token;
    } catch {
      if (operation.current === token) setError(action);
      return false;
    } finally {
      if (operation.current === token) {
        operation.current = undefined;
        setPending(undefined);
      }
    }
  }

  async function takeBack() {
    if (await run("take-back")) showUndo();
  }

  async function undo() {
    if (operation.current) return;
    if (deadline !== undefined && performance.now() >= deadline) {
      showReopened();
      return;
    }

    if (await run("undo")) {
      if (undoButton.current?.contains(document.activeElement)) {
        focusTarget.current = "recorded";
      }
      setDeadline(undefined);
      setState("recorded");
    }
  }

  return {
    state,
    remaining,
    deadline,
    pending,
    error,
    trigger,
    undoButton,
    reopened,
    run,
    takeBack,
    showUndo,
    undo,
  };
}
