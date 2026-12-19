import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import {
  Popover,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import { Switch, SwitchThumb } from "@lorebay/ui/switch";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Check, ChevronDown } from "lucide-react";
import { useId, useState } from "react";
import type { ResultChoice, TaskView } from "./use-task";
import css from "./version-switcher.module.css";

export function resultChoices(view: TaskView): readonly ResultChoice[] {
  return (
    view.resultChoices ??
    view.resultVersions?.map((version) => ({
      key: `saved:${String(version)}`,
      label: `Version ${String(version)}`,
      version,
      attempt: version,
      kind: "saved" as const,
    })) ??
    []
  );
}

function activeChoice(
  view: TaskView,
  choices: readonly ResultChoice[],
): ResultChoice | undefined {
  const key =
    view.selectedChoice ??
    (view.version > 0
      ? `saved:${String(view.version)}`
      : (choices[0]?.key ?? ""));
  return choices.find((choice) => choice.key === key) ?? choices[0];
}

function choiceTitle(choice: ResultChoice) {
  return choice.kind === "current"
    ? choice.label
    : `Version ${String(choice.version)}`;
}

function formattedReview(words: string | undefined) {
  if (!words) return undefined;
  return `${words.charAt(0).toUpperCase()}${words.slice(1)}`;
}

function choiceMeta(choice: ResultChoice) {
  if (choice.kind === "current") return undefined;
  return [
    `attempt ${String(choice.attempt)}`,
    formattedReview(choice.review),
    choice.date,
  ]
    .filter(Boolean)
    .join(" · ");
}

function VersionRows({
  choices,
  current,
  focusOrigin,
  onSelect,
}: {
  choices: readonly ResultChoice[];
  current: string | undefined;
  focusOrigin: "pointer" | "keyboard";
  onSelect: (choice: ResultChoice) => void;
}) {
  return (
    <ul className={css.rows}>
      {choices.map((choice) => {
        const meta = choiceMeta(choice);
        const active = choice.key === current;
        return (
          <li key={choice.key}>
            <button
              type="button"
              className={css.row}
              data-focus-origin={focusOrigin}
              aria-current={active ? "true" : undefined}
              onClick={() => {
                onSelect(choice);
              }}
            >
              <span className={css.rowWords}>
                <strong>{choiceTitle(choice)}</strong>
                {meta && <span className={css.meta}>{meta}</span>}
              </span>
              {active && (
                <span className={css.check}>
                  <Icon icon={Check} />
                </span>
              )}
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** Switches between a result's versions, newest first, on a computer and on a phone. */
export function VersionSwitcher({
  view,
  className,
}: {
  view: TaskView;
  className?: string;
}) {
  const choices = resultChoices(view);
  const current = activeChoice(view, choices);
  const [open, setOpen] = useState(false);
  const [focusOrigin, setFocusOrigin] = useState<"pointer" | "keyboard">(
    "keyboard",
  );
  const switchId = useId();
  const loadingVersion = view.versionPage?.loading;
  const selectedDoc =
    view.documents.find(({ id }) =>
      [view.resultFile, view.previewFile, view.reading?.fileId].includes(id),
    ) ?? view.documents[0];
  const comparable = Boolean(selectedDoc && !selectedDoc.singleVersion);
  const latest =
    view.latestVersion ??
    choices.reduce(
      (newest, choice) => Math.max(newest, choice.version),
      view.version,
    );
  if (choices.length < 2 || !current) return null;
  const choose = (choice: ResultChoice) => {
    setOpen(false);
    view.chooseChoice(choice);
  };
  const trigger = (
    <Button
      variant="ghost"
      size={view.phone ? "touch" : "md"}
      trailingIcon={ChevronDown}
      className={[css.trigger, className].filter(Boolean).join(" ")}
      disabled={loadingVersion !== undefined}
      data-result-version=""
      onPointerDown={() => {
        setFocusOrigin("pointer");
      }}
      onKeyDownCapture={() => {
        setFocusOrigin("keyboard");
      }}
    >
      {choiceTitle(current)}
    </Button>
  );
  const sheet = view.phone && latest > 1 && comparable && (
    <PhoneSheetAction
      variant="secondary"
      className={css.compareAction}
      onClick={() => {
        setOpen(false);
        view.openCompare();
      }}
    >
      Compare version {String(latest - 1)} and {String(latest)}
    </PhoneSheetAction>
  );
  return (
    <>
      {view.phone ? (
        <>
          <Button
            variant="ghost"
            size="touch"
            trailingIcon={ChevronDown}
            className={[css.trigger, className].filter(Boolean).join(" ")}
            disabled={loadingVersion !== undefined}
            aria-haspopup="dialog"
            data-result-version=""
            onPointerDown={() => {
              setFocusOrigin("pointer");
            }}
            onKeyDownCapture={() => {
              setFocusOrigin("keyboard");
            }}
            onClick={() => {
              setOpen(true);
            }}
          >
            {choiceTitle(current)}
          </Button>
          <PhoneSheet open={open} onOpenChange={setOpen}>
            <PhoneSheetContent
              variant="question"
              size="resting"
              title="Versions"
              onKeyDownCapture={() => {
                setFocusOrigin("keyboard");
              }}
              onPointerDownCapture={() => {
                setFocusOrigin("pointer");
              }}
            >
              <VersionRows
                choices={choices}
                current={current.key}
                focusOrigin={focusOrigin}
                onSelect={choose}
              />
              {view.version > 1 && comparable && (
                <div className={css.switchRow}>
                  <label htmlFor={switchId}>Show changes</label>
                  <Switch
                    id={switchId}
                    checked={view.readingMode === "changes"}
                    onCheckedChange={(checked) => {
                      view.setReadingMode(checked ? "changes" : "whole");
                    }}
                  >
                    <SwitchThumb />
                  </Switch>
                </div>
              )}
              {sheet}
            </PhoneSheetContent>
          </PhoneSheet>
        </>
      ) : (
        <Popover open={open} onOpenChange={setOpen} presentation="popover">
          <PopoverTrigger render={trigger} />
          <PopoverContent
            align="end"
            className={css.popover}
            onKeyDownCapture={() => {
              setFocusOrigin("keyboard");
            }}
            onPointerDownCapture={() => {
              setFocusOrigin("pointer");
            }}
          >
            <VisuallyHidden>
              <PopoverTitle>Versions</PopoverTitle>
            </VisuallyHidden>
            <VersionRows
              choices={choices}
              current={current.key}
              focusOrigin={focusOrigin}
              onSelect={choose}
            />
          </PopoverContent>
        </Popover>
      )}
      <VisuallyHidden role="status">
        {loadingVersion !== undefined &&
          `Loading version ${String(loadingVersion)}`}
      </VisuallyHidden>
    </>
  );
}
