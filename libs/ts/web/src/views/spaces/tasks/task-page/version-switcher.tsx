import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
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

export function resultChoices(
  view: TaskView,
  t: Translate,
): readonly ResultChoice[] {
  return (
    view.resultChoices ??
    view.resultVersions?.map((version) => ({
      key: `saved:${String(version)}`,
      label: t("web.tasks.taskPage.versionLabel", { version }),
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

function choiceTitle(t: Translate, choice: ResultChoice) {
  return choice.kind === "current"
    ? choice.label
    : t("web.tasks.taskPage.versionLabel", { version: choice.version });
}

function formattedReview(words: string | undefined) {
  if (!words) return undefined;
  return `${words.charAt(0).toUpperCase()}${words.slice(1)}`;
}

function choiceMeta(
  t: Translate,
  format: ReturnType<typeof useFormats>,
  choice: ResultChoice,
) {
  if (choice.kind === "current") return undefined;
  return format.list(
    [
      t("web.tasks.taskPage.attemptLower", { attempt: choice.attempt }),
      formattedReview(choice.review),
      choice.date,
    ].filter((part): part is string => Boolean(part)),
    "dot",
  );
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
  const t = useTranslations();
  const format = useFormats();
  return (
    <ul className={css.rows}>
      {choices.map((choice) => {
        const meta = choiceMeta(t, format, choice);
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
                <strong>{choiceTitle(t, choice)}</strong>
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
  align = "end",
}: {
  view: TaskView;
  className?: string;
  align?: "start" | "end";
}) {
  const t = useTranslations();
  const choices = resultChoices(view, t);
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
  const comparable = Boolean(
    !view.versionPage?.unavailable && selectedDoc && !selectedDoc.singleVersion,
  );
  const latest =
    view.latestVersion ??
    choices.reduce(
      (newest, choice) => Math.max(newest, choice.version),
      view.version,
    );
  if (choices.length < 2 || !current) return null;
  const choose = (choice: ResultChoice) => {
    setOpen(false);
    if (choice.key === current.key) return;
    view.chooseChoice(choice);
  };
  const triggerClassName = [
    align === "start" ? css.startTrigger : css.trigger,
    className,
  ]
    .filter(Boolean)
    .join(" ");
  const trigger = (
    <Button
      variant="ghost"
      size={view.phone ? "touch" : "md"}
      trailingIcon={ChevronDown}
      className={triggerClassName}
      disabled={loadingVersion !== undefined}
      data-result-version=""
      onPointerDown={() => {
        setFocusOrigin("pointer");
      }}
      onKeyDownCapture={() => {
        setFocusOrigin("keyboard");
      }}
    >
      {choiceTitle(t, current)}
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
      {t("web.tasks.taskPage.compareVersionsAction", {
        older: latest - 1,
        newer: latest,
      })}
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
            className={triggerClassName}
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
            {choiceTitle(t, current)}
          </Button>
          <PhoneSheet open={open} onOpenChange={setOpen}>
            <PhoneSheetContent
              variant="question"
              size="resting"
              title={t("web.tasks.taskPage.versionsTitle")}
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
                  <label htmlFor={switchId}>
                    {t("web.tasks.taskPage.showChanges")}
                  </label>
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
            align={align}
            className={css.popover}
            onKeyDownCapture={() => {
              setFocusOrigin("keyboard");
            }}
            onPointerDownCapture={() => {
              setFocusOrigin("pointer");
            }}
          >
            <VisuallyHidden>
              <PopoverTitle>
                {t("web.tasks.taskPage.versionsTitle")}
              </PopoverTitle>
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
          t("web.tasks.taskPage.loadingVersion", { version: loadingVersion })}
      </VisuallyHidden>
    </>
  );
}
