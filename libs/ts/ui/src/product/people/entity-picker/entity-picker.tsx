"use client";

import { useTranslations } from "#translator";
import {
  Combobox,
  ComboboxChip,
  ComboboxChipRemove,
  ComboboxChips,
  ComboboxContent,
  ComboboxGroup,
  ComboboxGroupLabel,
  ComboboxInput,
  ComboboxItem,
  ComboboxItemIndicator,
  ComboboxList,
  ComboboxTrigger,
} from "@ui-sdk/react/combobox";
import { Check, ChevronsUpDown, Plus, Search, X } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import {
  foldedWords,
  foldLetters,
  matchesFoldedTerm,
} from "../../../format/search-text";
import { Icon } from "../../../icon";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../../../patterns/phone-sheet";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { Tile, type TileProps } from "../../../primitives/tile";
import { cx } from "../../../styles/cx";
import { AgentMark } from "../../shared/agent-mark";
import { personInitials } from "../../shared/person-initials";
import styles from "./entity-picker.module.css";

type Option = {
  id: string;
  name: string;
  disabledReason?: string;
};

export type EntityPickerPerson = Option & {
  kind: "person";
  self?: boolean;
  imageSrc?: string;
};

export type EntityPickerAgent = Option & {
  kind: "agent";
  harness?: string;
  tone?: Exclude<TileProps["tone"], "inverse">;
  sponsor?: string;
};

export type EntityPickerOption = EntityPickerPerson | EntityPickerAgent;

type PickerProps = {
  space: string;
  presentation?: "auto" | "popover" | "sheet";
  name?: string;
  disabled?: boolean;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  className?: string;
};

export type EntityPickerProps = PickerProps &
  (
    | {
        variant?: "owner";
        options: readonly EntityPickerPerson[];
        value: string | null;
        onValueChange: (value: string | null) => void;
      }
    | {
        variant: "feed";
        options: readonly EntityPickerOption[];
        value: readonly string[];
        onValueChange: (value: string[]) => void;
      }
  );

const phoneViewport = "(width < 640px) and (pointer: coarse)";

function subscribeToPhone(onChange: () => void) {
  const media = window.matchMedia(phoneViewport);
  media.addEventListener("change", onChange);
  return () => {
    media.removeEventListener("change", onChange);
  };
}

function isPhoneViewport() {
  return window.matchMedia(phoneViewport).matches;
}

function renderOnServer() {
  return false;
}

function Face({
  option,
  compact = false,
}: {
  option: EntityPickerOption;
  compact?: boolean;
}) {
  if (option.kind === "agent") {
    return (
      <Tile
        letter={personInitials(option.name, 1)}
        tone={option.tone}
        size="xs"
      />
    );
  }

  return (
    <Avatar size={compact ? "xs" : "sm"} aria-hidden="true">
      {option.imageSrc && <AvatarImage src={option.imageSrc} alt="" />}
      <AvatarFallback>{personInitials(option.name, 1)}</AvatarFallback>
    </Avatar>
  );
}

function PersonName({ person }: { person: EntityPickerPerson }) {
  const t = useTranslations();
  return (
    <>
      {person.name}
      {person.self && (
        <span className={styles.self}>{t("ui.people.entityPicker.you")}</span>
      )}
    </>
  );
}

function enabledResults(input: HTMLInputElement) {
  const listId = input.getAttribute("aria-controls");
  const list = listId ? input.ownerDocument.getElementById(listId) : null;
  return list?.querySelectorAll<HTMLElement>(
    '[role="option"]:not([aria-disabled="true"])',
  );
}

function highlightResult(option: HTMLElement) {
  // The SDK exposes pointer highlighting but no public boundary navigation.
  option.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, pointerType: "mouse" }),
  );
}

function Result({
  option,
  multi,
}: {
  option: EntityPickerOption;
  multi: boolean;
}) {
  return (
    <ComboboxItem
      className={styles.option}
      value={option.id}
      data-entity-id={option.id}
      label={option.name}
      disabled={!!option.disabledReason}
    >
      {option.kind === "agent" ? (
        <span className={styles.agentResult}>
          <AgentMark
            name={option.name}
            harness={option.harness}
            tone={option.tone}
            sponsor={option.disabledReason ? undefined : option.sponsor}
            variant="picker"
            nested
          />
          {option.disabledReason && (
            <small className={cx(styles.reason, styles.agentReason)}>
              {option.disabledReason}
            </small>
          )}
        </span>
      ) : (
        <>
          <Face option={option} />
          <span className={styles.resultText}>
            <span className={styles.resultName}>
              <PersonName person={option} />
            </span>
            {option.disabledReason && (
              <small className={styles.reason}>{option.disabledReason}</small>
            )}
          </span>
        </>
      )}
      <span className={styles.indicator} aria-hidden="true">
        <ComboboxItemIndicator>
          <Icon icon={Check} />
        </ComboboxItemIndicator>
        {multi && !option.disabledReason && (
          <Icon icon={Plus} className={styles.addIndicator} />
        )}
      </span>
    </ComboboxItem>
  );
}

type PickerResultsProps = {
  people: readonly EntityPickerPerson[];
  agents: readonly EntityPickerAgent[];
  multi: boolean;
  label: string;
  space: string;
  query: string;
  sheet: boolean;
  noteId: string;
  inputRef: RefObject<HTMLInputElement | null>;
};

function PickerResults({
  people,
  agents,
  multi,
  label,
  space,
  query,
  sheet,
  noteId,
  inputRef,
}: PickerResultsProps) {
  const t = useTranslations();
  const placeholder = t("ui.people.entityPicker.search", {
    multi: multi ? "yes" : "no",
    space: `\u2068${space}\u2069`,
  });
  const empty = people.length === 0 && agents.length === 0;

  function handleSearchKey(event: KeyboardEvent<HTMLInputElement>) {
    const input = event.currentTarget;
    const boundary =
      event.ctrlKey && (event.key === "Home" || event.key === "End");
    const selectFirst =
      sheet &&
      event.key === "Enter" &&
      !event.nativeEvent.isComposing &&
      !input.hasAttribute("aria-activedescendant");
    if (!boundary && !selectFirst) return;
    const options = enabledResults(input);
    const option = options?.[event.key === "End" ? options.length - 1 : 0];
    if (boundary) event.preventDefault();
    if (option) {
      highlightResult(option);
      if (boundary) option.scrollIntoView({ block: "nearest" });
    }
  }
  return (
    <>
      <div className={styles.search}>
        <Icon icon={Search} className={styles.searchIcon} />
        <ComboboxInput
          className={styles.input}
          ref={inputRef}
          aria-label={placeholder}
          aria-describedby={multi ? undefined : noteId}
          placeholder={placeholder}
          autoComplete="off"
          spellCheck={false}
          onKeyDown={handleSearchKey}
        />
      </div>
      {empty && (
        <p className={styles.empty} role="status">
          {query.trim()
            ? t("ui.people.entityPicker.noMatch", {
                query: `\u2068${query.trim()}\u2069`,
                space: `\u2068${space}\u2069`,
              })
            : t("ui.people.entityPicker.empty", {
                multi: multi ? "yes" : "no",
                space: `\u2068${space}\u2069`,
              })}
        </p>
      )}
      <ComboboxList
        className={styles.list}
        aria-label={label}
        data-empty={empty ? "" : undefined}
      >
        {people.length > 0 && (
          <ComboboxGroup className={styles.group}>
            <ComboboxGroupLabel className={styles.groupLabel}>
              {t("ui.people.entityPicker.people")}
            </ComboboxGroupLabel>
            {people.map((option) => (
              <Result key={option.id} option={option} multi={multi} />
            ))}
          </ComboboxGroup>
        )}
        {agents.length > 0 && (
          <ComboboxGroup className={styles.group}>
            <ComboboxGroupLabel className={styles.groupLabel}>
              {t("ui.people.entityPicker.agents")}
            </ComboboxGroupLabel>
            {agents.map((option) => (
              <Result key={option.id} option={option} multi={multi} />
            ))}
          </ComboboxGroup>
        )}
      </ComboboxList>
      {!multi && (
        <p id={noteId} className={styles.footer}>
          {t("ui.people.entityPicker.ownerNote")}
        </p>
      )}
    </>
  );
}

type ComboChange = NonNullable<
  ComponentProps<typeof Combobox<string, boolean>>["onValueChange"]
>;

export function EntityPicker(props: EntityPickerProps) {
  const t = useTranslations();
  const {
    presentation = "auto",
    className,
    defaultOpen = false,
    disabled,
    name,
    onOpenChange,
    options,
    space,
  } = props;
  const multi = props.variant === "feed";
  const label = multi
    ? t("ui.people.entityPicker.from")
    : t("ui.people.entityPicker.goalOwner");
  const usePhone = useSyncExternalStore(
    subscribeToPhone,
    isPhoneViewport,
    renderOnServer,
  );
  const sheet =
    presentation === "sheet" || (presentation === "auto" && usePhone);
  const [internalOpen, setInternalOpen] = useState(defaultOpen);
  const open = !disabled && (props.open ?? internalOpen);
  const [query, setQuery] = useState("");
  const [anchor, setAnchor] = useState<HTMLDivElement | null>(null);
  const labelId = useId();
  const valueId = useId();
  const hintId = useId();
  const noteId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const restoreFocus = useRef(false);
  const previousOpen = useRef(open);
  const desktopHighlight = useRef<string | null>(null);
  const all: readonly EntityPickerOption[] = options;
  const people = all.filter((option) => option.kind === "person");
  const agents = multi ? all.filter((option) => option.kind === "agent") : [];
  const choices = [...people, ...agents];
  const byId = new Map(choices.map((option) => [option.id, option]));
  const owner = people.find(
    (person) => person.id === props.value && !person.disabledReason,
  );
  const selected =
    props.variant === "feed"
      ? Array.from(new Set(props.value)).flatMap((id) => {
          const option = byId.get(id);
          return option ? [option] : [];
        })
      : [];
  const needles = foldedWords(query);
  const matches = (option: EntityPickerOption) => {
    if (!query.trim()) return true;
    if (!needles.length) return false;
    const foldedName = foldLetters(option.name);
    const words = foldedName.split(/\s+/u);
    return needles.every((needle) =>
      matchesFoldedTerm(words, foldedName, needle),
    );
  };

  function requestOpen(next: boolean) {
    if (props.open === undefined) setInternalOpen(next);
    if (next && sheet) setQuery("");
    onOpenChange?.(next);
  }

  const changeValue: ComboChange = (value, details) => {
    if (props.variant === "feed") {
      const previous = new Set(selected.map((option) => option.id));
      const next = Array.isArray(value)
        ? value.filter(
            (id) =>
              byId.has(id) &&
              (previous.has(id) || !byId.get(id)?.disabledReason),
          )
        : [];
      props.onValueChange(next);
      if (
        details.reason === "remove-press" &&
        details.event?.type === "click"
      ) {
        queueMicrotask(() => {
          triggerRef.current?.focus({ preventScroll: true });
        });
      }
      return;
    }

    if (typeof value === "string") {
      const next = byId.get(value);
      if (next?.kind !== "person" || !!next.disabledReason) {
        details.cancel();
        return;
      }
      props.onValueChange(next.id);
    } else if (details.reason === "input-change") {
      // Deleting a search query should preserve the selected owner.
      details.cancel();
    } else {
      props.onValueChange(null);
    }
  };

  useLayoutEffect(() => {
    const input = inputRef.current;
    if (open && !previousOpen.current && !sheet && input) {
      input.focus({ preventScroll: true });
      const id = desktopHighlight.current;
      const option =
        id === null
          ? undefined
          : Array.from(enabledResults(input) ?? []).find(
              (result) => result.dataset.entityId === id,
            );
      if (option) {
        highlightResult(option);
        option.scrollIntoView({ block: "nearest" });
      } else {
        desktopHighlight.current = null;
      }
    }
    previousOpen.current = open;
  }, [open, sheet]);

  useLayoutEffect(() => {
    const input = inputRef.current;
    const activeId = input?.getAttribute("aria-activedescendant");
    if (!input || !activeId) return;
    const active = input.ownerDocument.getElementById(activeId);
    if (active && active.getAttribute("aria-disabled") !== "true") return;
    const next = enabledResults(input)?.[0];
    if (next) highlightResult(next);
    else input.removeAttribute("aria-activedescendant");
  });

  const Trigger = sheet ? PhoneSheetTrigger : ComboboxTrigger;
  const field = (
    <div className={styles.field} ref={setAnchor}>
      <span id={labelId} className={styles.label}>
        {label}
      </span>
      {multi ? (
        <ComboboxChips
          className={styles.chips}
          aria-labelledby={labelId}
          data-expanded={open ? "" : undefined}
        >
          {selected.map((option) => (
            <ComboboxChip
              key={option.id}
              value={option.id}
              className={styles.chip}
            >
              <Face option={option} compact />
              <span className={styles.chipName}>{option.name}</span>
              <ComboboxChipRemove
                value={option.id}
                render={
                  <IconButton
                    icon={X}
                    label={t("ui.people.entityPicker.remove", {
                      name: `\u2068${option.name}\u2069`,
                    })}
                    size="sm"
                    tabIndex={0}
                  />
                }
                className={styles.remove}
              >
                <Icon icon={X} className={styles.removeIcon} />
              </ComboboxChipRemove>
            </ComboboxChip>
          ))}
          <Trigger
            render={<Button variant="ghost" size="sm" />}
            ref={triggerRef}
            className={styles.add}
            disabled={disabled}
            aria-expanded={sheet ? open : undefined}
            aria-haspopup={sheet ? undefined : "listbox"}
            aria-labelledby={`${labelId} ${valueId}`}
            aria-describedby={hintId}
          >
            <Icon icon={Plus} className={styles.fieldIcon} />
            <span id={valueId}>{t("ui.people.entityPicker.add")}</span>
          </Trigger>
        </ComboboxChips>
      ) : (
        <div className={styles.ownerField}>
          <Trigger
            ref={triggerRef}
            className={styles.owner}
            data-occupied={owner ? "" : undefined}
            disabled={disabled}
            aria-expanded={sheet ? open : undefined}
            aria-haspopup={sheet ? undefined : "listbox"}
            aria-labelledby={`${labelId} ${valueId}`}
            aria-describedby={hintId}
          >
            <span
              id={valueId}
              className={styles.ownerName}
              data-placeholder={owner ? undefined : ""}
            >
              {owner ? (
                <PersonName person={owner} />
              ) : (
                t("ui.people.entityPicker.pickOwner")
              )}
            </span>
            <Icon
              icon={ChevronsUpDown}
              className={cx(styles.fieldIcon, styles.chevrons)}
            />
          </Trigger>
          {owner && (
            <span className={styles.ownerFace}>
              <Face option={owner} />
            </span>
          )}
        </div>
      )}
      <p id={hintId} className={styles.hint}>
        {multi
          ? t("ui.people.entityPicker.feedHint")
          : t("ui.people.entityPicker.ownerHint")}
      </p>
    </div>
  );
  const results: ReactNode = (
    <PickerResults
      people={people.filter(matches)}
      agents={agents.filter(matches)}
      multi={multi}
      label={label}
      space={space}
      query={query}
      sheet={sheet}
      noteId={noteId}
      inputRef={inputRef}
    />
  );

  return (
    <div
      className={cx(styles.root, className)}
      data-variant={multi ? "feed" : "owner"}
    >
      <Combobox<string, boolean>
        name={name}
        disabled={disabled}
        open={open}
        onOpenChange={(next, details) => {
          if (sheet) {
            details.cancel();
            return;
          }
          if (
            details.reason === "focus-out" &&
            details.event instanceof FocusEvent &&
            details.event.relatedTarget === triggerRef.current
          ) {
            details.cancel();
            return;
          }
          restoreFocus.current =
            !next &&
            (details.reason === "item-press" ||
              details.reason === "escape-key" ||
              details.reason === "trigger-press");
          requestOpen(next);
        }}
        onOpenChangeComplete={(next) => {
          if (!next && restoreFocus.current) {
            triggerRef.current?.focus({ preventScroll: true });
            restoreFocus.current = false;
          }
        }}
        multiple={multi}
        value={
          multi ? selected.map((option) => option.id) : (owner?.id ?? null)
        }
        onValueChange={changeValue}
        query={query}
        onQueryChange={(next, details) => {
          if (details.reason === "input-change") setQuery(next);
        }}
        onHighlight={(value) => {
          if (!sheet && open && previousOpen.current) {
            desktopHighlight.current = value;
          }
        }}
        filter={false}
        keepQuery
        autoHighlight={sheet ? true : "always"}
        dismissible={!sheet}
        presentation="popover"
      >
        {sheet ? (
          <PhoneSheet open={open} onOpenChange={requestOpen}>
            {field}
            <PhoneSheetContent
              title={label}
              className={styles.sheet}
              initialFocus="content"
            >
              <div className={styles.sheetResults}>{results}</div>
            </PhoneSheetContent>
          </PhoneSheet>
        ) : (
          <>
            {field}
            <ComboboxContent
              className={styles.popover}
              anchor={anchor?.querySelector<HTMLElement>(
                multi ? '[data-slot="combobox-chips"]' : "button",
              )}
              sideOffset={6}
              align="start"
            >
              {results}
            </ComboboxContent>
          </>
        )}
      </Combobox>
    </div>
  );
}
