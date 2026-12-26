import { useTranslations } from "#translator";
import { reconciliationSpace } from "../../story-data/work-examples";
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { Button } from "../../../primitives/button";
import { ManualCopy } from "../../shared/manual-copy";
import {
  exampleAgentJoinPrompt,
  exampleJoinCodes,
} from "../../story-data/agent-join-prompt";
import { space as sampleSpace, world } from "../../story-data/world";
import {
  GetStarted,
  isGetStartedHidden,
  type GetStartedProps,
} from "./get-started";
import { useGetStartedVisibility } from "./get-started-visibility";
import styles from "./get-started.stories.module.css";

const sampleJoinSpaces = [
  {
    name: sampleSpace("research")?.name,
    slug: "research",
    code: exampleJoinCodes.research,
  },
  {
    name: sampleSpace("crew")?.name,
    slug: "crew",
    code: exampleJoinCodes.crew,
  },
  {
    name: reconciliationSpace.name,
    slug: reconciliationSpace.id,
    code: reconciliationSpace.joinCode,
  },
];

type CopyAttempt = {
  value: string;
  resolve: () => void;
  reject: (error: Error) => void;
};

export function GetStartedCopyExample(props: GetStartedProps) {
  const t = useTranslations();
  const ownVisibility = !props.visibility && !props.preview;
  const standalone = useGetStartedVisibility({
    eligible: ownVisibility && !isGetStartedHidden(props),
  });
  const visibility = props.visibility ?? standalone;
  const active =
    props.step === "join" &&
    !props.editing &&
    !props.preview &&
    !props.onCopyJoinPrompt &&
    (!props.state || props.state.kind === "ready") &&
    !isGetStartedHidden({ ...props, hidden: visibility.hidden });
  const { agent, space, tool } = props.data;
  const example = sampleJoinSpaces.find(({ name }) => name === space);
  const context = useMemo(
    () => (active && example ? { agent, space, tool, example } : undefined),
    [active, agent, space, tool, example],
  );
  const [manual, setManual] = useState<{
    context: NonNullable<typeof context>;
    value: string;
    waiting: boolean;
  }>();
  if (manual && manual.context !== context) setManual(undefined);
  const pending = useRef<CopyAttempt>(undefined);
  const [manualAttempt, setManualAttempt] = useState(0);
  const fallback = useRef<HTMLDivElement>(null);

  function copy() {
    if (!context)
      return Promise.reject(new Error("The join step is inactive."));
    setManual(undefined);
    return new Promise<void>((resolve, reject) => {
      const value = exampleAgentJoinPrompt(
        { name: context.space, slug: context.example.slug },
        world.org,
        context.example.code,
      );
      const attempt = { value, resolve, reject };
      pending.current = attempt;
      void Promise.resolve()
        .then(() => navigator.clipboard.writeText(value))
        .then(
          () => {
            if (pending.current !== attempt) return;
            pending.current = undefined;
            resolve();
          },
          () => {
            if (pending.current === attempt) {
              setManualAttempt((current) => current + 1);
              setManual({ context, value, waiting: true });
            }
          },
        );
    });
  }

  function cancel() {
    const attempt = pending.current;
    pending.current = undefined;
    setManual((current) => current && { ...current, waiting: false });
    attempt?.reject(new Error("Manual copy canceled."));
  }

  const nativeCopy = useEffectEvent((event: ClipboardEvent) => {
    const attempt = pending.current;
    const block = fallback.current;
    const selection = block?.ownerDocument.getSelection();
    if (
      !event.isTrusted ||
      !event.clipboardData ||
      !manual?.waiting ||
      manual.context !== context ||
      !attempt ||
      !block ||
      !selection ||
      !block.contains(selection.anchorNode) ||
      !block.contains(selection.focusNode) ||
      selection.toString() !== attempt.value
    )
      return;

    // Completing the step removes the selection before the browser can copy it.
    event.clipboardData.setData("text/plain", attempt.value);
    event.preventDefault();
    pending.current = undefined;
    setManual(undefined);
    attempt.resolve();
  });

  useLayoutEffect(
    () => () => {
      const attempt = pending.current;
      pending.current = undefined;
      attempt?.reject(new Error("The join step changed."));
    },
    [context],
  );

  useEffect(() => {
    document.addEventListener("copy", nativeCopy);
    return () => {
      document.removeEventListener("copy", nativeCopy);
    };
  }, []);

  return (
    <>
      <GetStarted
        {...props}
        visibility={visibility}
        onCopyJoinPrompt={
          props.preview
            ? undefined
            : (props.onCopyJoinPrompt ?? (context ? copy : undefined))
        }
      />
      {ownVisibility && visibility.feedback}
      {manual && manual.context === context && (
        <div ref={fallback} className={styles.copyFallback}>
          <ManualCopy
            key={manualAttempt}
            className={styles.manualCopy}
            value={manual.value}
            label={t("ui.homeWidgets.getStarted.manualCopyLabel")}
          />
          {manual.waiting && (
            <Button size="sm" variant="ghost" onClick={cancel}>
              {t("ui.homeWidgets.getStarted.cancelCopy")}
            </Button>
          )}
        </div>
      )}
    </>
  );
}
