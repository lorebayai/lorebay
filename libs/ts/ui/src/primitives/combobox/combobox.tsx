"use client";

import { useTranslations } from "#translator";
import {
  Combobox as UiCombobox,
  ComboboxChip as UiComboboxChip,
  ComboboxChipRemove as UiComboboxChipRemove,
  ComboboxChips as UiComboboxChips,
  ComboboxContent as UiComboboxContent,
  ComboboxEmpty as UiComboboxEmpty,
  ComboboxGroup as UiComboboxGroup,
  ComboboxGroupLabel as UiComboboxGroupLabel,
  ComboboxInput as UiComboboxInput,
  ComboboxItem as UiComboboxItem,
  ComboboxItemIndicator as UiComboboxItemIndicator,
  ComboboxLabel as UiComboboxLabel,
  ComboboxList as UiComboboxList,
  ComboboxStatus,
  ComboboxTrigger as UiComboboxTrigger,
  ComboboxValue,
  createComboboxController,
  type ComboboxProps as UiComboboxProps,
  type ListItem,
} from "@ui-sdk/react/combobox";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Check, ChevronDown, ChevronRight, Search, X } from "lucide-react";
import {
  createContext,
  useContext,
  useRef,
  useState,
  type ComponentProps,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { Icon } from "../../icon";
import { foldLetters, matchesFoldedTerm, useFormats } from "../../format";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import { Button } from "../button";
import { searchWords } from "../search-field/search-words";
import styles from "./combobox.module.css";

export { ComboboxStatus, ComboboxValue, createComboboxController };

export type ComboboxProps<
  T = string,
  Multiple extends boolean | undefined = false,
> = UiComboboxProps<T, Multiple>;

const ComboboxMotion = createContext<"instant" | "fade" | undefined>(undefined);
const ComboboxTriggerRef =
  createContext<RefObject<HTMLButtonElement | null> | null>(null);

export function matchesComboboxQuery(label: string, query: string) {
  if (!query.trim()) return true;
  const needle = foldLetters(query).trim();
  if (!needle) return false;
  const name = foldLetters(label);
  if (name.startsWith(needle)) return true;
  // Keep raw tokens (UTC-5, G-2, (EU)) and original separator tokens alongside segmented words.
  const words = [
    ...name.split(/\s+/u),
    ...name.split(/[\s.@_-]+/u),
    ...name.split(/[\s.@_,()（）]+/u),
    ...searchWords(label),
  ];
  return needle
    .split(/\s+/u)
    .every((part) => matchesFoldedTerm(words, name, part));
}

const matchWords = <T,>(item: ListItem<T>, query: string) =>
  matchesComboboxQuery(item.label, query) ||
  (item.keywords?.some((keyword) => matchesComboboxQuery(keyword, query)) ??
    false);

export function Combobox<
  T = string,
  Multiple extends boolean | undefined = false,
>(props: ComboboxProps<T, Multiple>) {
  const [motion, setMotion] = useState<"instant" | "fade">();
  const trigger = useRef<HTMLButtonElement>(null);
  const returnFocus = useRef(false);

  return (
    <ComboboxTriggerRef.Provider value={trigger}>
      <ComboboxMotion.Provider value={motion}>
        <UiCombobox<T, Multiple>
          {...props}
          presentation={props.presentation ?? "auto"}
          filter={props.filter ?? matchWords}
          autoHighlight={props.autoHighlight ?? "always"}
          loop={props.loop ?? true}
          onOpenChange={(open, details) => {
            props.onOpenChange?.(open, details);
            if (details.canceled) return;
            returnFocus.current =
              !open &&
              details.reason !== "focus-out" &&
              details.reason !== "window-blur";
            if (details.source === "keyboard" || details.source === "virtual") {
              setMotion("instant");
            } else if (
              details.reason !== "swipe" &&
              (document.documentElement.dataset.motion === "reduce" ||
                window.matchMedia("(prefers-reduced-motion: reduce)").matches)
            ) {
              setMotion("fade");
            } else {
              setMotion(undefined);
            }
          }}
          onOpenChangeComplete={(open) => {
            const button = trigger.current;
            if (button && !open && returnFocus.current) {
              const document = button.ownerDocument;
              // The SDK removes the popup input after the close callback.
              document.defaultView?.requestAnimationFrame(() => {
                if (
                  returnFocus.current &&
                  button.isConnected &&
                  document.activeElement === document.body
                ) {
                  button.focus({ preventScroll: true });
                }
              });
            }
            setMotion(undefined);
            props.onOpenChangeComplete?.(open);
          }}
        />
      </ComboboxMotion.Provider>
    </ComboboxTriggerRef.Provider>
  );
}

type StagedActions = {
  count: number;
  close: (event: Event, apply: boolean) => void;
};

const StagedSelection = createContext<StagedActions | null>(null);
const StagedFirstAction =
  createContext<RefObject<HTMLButtonElement | null> | null>(null);

export type StagedComboboxProps<T = string> = Omit<
  ComboboxProps<T, true>,
  | "multiple"
  | "value"
  | "defaultValue"
  | "onValueChange"
  | "controller"
  | "name"
  | "form"
  | "required"
  | "open"
  | "query"
  | "defaultQuery"
> & {
  /** Selection copied into the draft each time the picker opens. */
  value: T[];
  onApply: (value: T[]) => void;
};

export function StagedCombobox<T = string>({
  value,
  onApply,
  onOpenChange,
  onQueryChange,
  autoHighlight,
  keepQuery = true,
  ...props
}: StagedComboboxProps<T>) {
  const [controller] = useState(createComboboxController<T, true>);
  const [open, setOpen] = useState(props.defaultOpen ?? false);
  const [draft, setDraft] = useState(value);
  const [query, setQuery] = useState("");
  const firstAction = useRef<HTMLButtonElement>(null);

  function close(event: Event, apply: boolean) {
    if (apply && !draft.length) return;
    if (controller.close({ reason: "close-press", event }) && apply) {
      onApply(draft);
    }
  }

  return (
    <StagedSelection.Provider value={{ count: draft.length, close }}>
      <StagedFirstAction.Provider value={firstAction}>
        <Combobox<T, true>
          {...props}
          controller={controller}
          multiple
          keepQuery={keepQuery}
          autoHighlight={autoHighlight ?? (query.trim() ? "always" : true)}
          value={open ? draft : value}
          query={query}
          onValueChange={setDraft}
          onQueryChange={(next, details) => {
            onQueryChange?.(next, details);
            if (!details.canceled) setQuery(next);
          }}
          onOpenChange={(next, details) => {
            onOpenChange?.(next, details);
            if (details.canceled) return;
            if (next) {
              setDraft(value);
              setQuery("");
            }
            setOpen(next);
          }}
        />
      </StagedFirstAction.Provider>
    </StagedSelection.Provider>
  );
}

export type ComboboxActionsProps = Omit<PartProps<"div">, "children"> & {
  cancelLabel?: string;
  emptyLabel?: string;
  addLabel?: (count: number) => string;
};

export function ComboboxActions({
  cancelLabel,
  emptyLabel,
  addLabel,
  className,
  render,
  ...props
}: ComboboxActionsProps) {
  const t = useTranslations();
  const formats = useFormats();
  const staged = useContext(StagedSelection);
  const firstAction = useContext(StagedFirstAction);
  if (!staged) return null;
  const cancelText = cancelLabel ?? t("ui.primitives.combobox.cancel");
  const emptyText = emptyLabel ?? t("ui.primitives.combobox.empty");
  const addText = addLabel
    ? addLabel(staged.count)
    : t("ui.primitives.combobox.add", { count: formats.number(staged.count) });

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.actions, className),
        children: (
          <>
            <Button
              variant="ghost"
              ref={firstAction}
              onClick={(event) => {
                staged.close(event.nativeEvent, false);
              }}
            >
              {cancelText}
            </Button>
            <Button
              variant="primary"
              className={styles.addButton}
              disabled={staged.count === 0}
              onClick={(event) => {
                staged.close(event.nativeEvent, true);
              }}
            >
              {staged.count ? addText : emptyText}
            </Button>
          </>
        ),
      },
      props,
    ),
    render,
  );
}

type StyledProps<T> = Omit<T, "className"> & { className?: string };

export type ComboboxTriggerProps = StyledProps<
  ComponentProps<typeof UiComboboxTrigger>
> & {
  variant?: "field" | "row" | "button";
};

export function ComboboxTrigger({
  className,
  variant = "field",
  tabIndex = 0,
  children,
  ...props
}: ComboboxTriggerProps) {
  const chevron = variant === "field" ? ChevronDown : ChevronRight;
  const trigger = useContext(ComboboxTriggerRef);
  return (
    <UiComboboxTrigger
      {...mergeProps({ ref: trigger }, nativeFocusOriginProps, props)}
      className={cx(styles.trigger, className)}
      data-variant={variant}
      tabIndex={tabIndex}
    >
      {(state) => (
        <>
          {typeof children === "function" ? children(state) : children}
          {variant !== "button" && (
            <Icon icon={chevron} className={styles.chevron} />
          )}
        </>
      )}
    </UiComboboxTrigger>
  );
}

export type ComboboxContentProps = StyledProps<
  ComponentProps<typeof UiComboboxContent>
> & {
  variant?: "single" | "multiple";
};

export function ComboboxContent({
  className,
  variant = "single",
  align = "start",
  sideOffset = 6,
  ...props
}: ComboboxContentProps) {
  const motion = useContext(ComboboxMotion);
  return (
    <UiComboboxContent
      {...props}
      align={align}
      sideOffset={sideOffset}
      className={cx(styles.content, className)}
      data-variant={variant}
      data-combobox-motion={motion}
    />
  );
}

export type ComboboxLabelProps = StyledProps<
  ComponentProps<typeof UiComboboxLabel>
>;

export function ComboboxLabel({ className, ...props }: ComboboxLabelProps) {
  return <UiComboboxLabel {...props} className={cx(styles.label, className)} />;
}

export type ComboboxInputProps = StyledProps<
  ComponentProps<typeof UiComboboxInput>
> & {
  variant?: "search" | "plain";
};

export function ComboboxInput({
  className,
  variant = "search",
  render,
  ...props
}: ComboboxInputProps) {
  const firstAction = useContext(StagedFirstAction);
  function tabToActions(event: KeyboardEvent<HTMLInputElement>) {
    if (
      event.key !== "Tab" ||
      event.shiftKey ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    )
      return;
    const action = firstAction?.current;
    if (!action || action.closest("[inert]")) return;
    // The SDK treats Tab from its search as dismissal, even with a footer.
    event.preventDefault();
    action.focus({ preventScroll: true });
  }

  return (
    <UiComboboxInput
      autoComplete="off"
      autoCapitalize="none"
      spellCheck={false}
      enterKeyHint="done"
      {...mergeProps(firstAction ? { onKeyDown: tabToActions } : {}, props)}
      className={cx(styles.input, className)}
      render={
        variant === "plain"
          ? render
          : (inputProps, state) => (
              <label className={styles.search}>
                <Icon icon={Search} className={styles.searchIcon} />
                {renderElement("input", inputProps, render, state)}
              </label>
            )
      }
    />
  );
}

export type ComboboxListProps = StyledProps<
  ComponentProps<typeof UiComboboxList>
>;

export function ComboboxList({ className, ...props }: ComboboxListProps) {
  return <UiComboboxList {...props} className={cx(styles.list, className)} />;
}

export type ComboboxGroupProps = StyledProps<
  ComponentProps<typeof UiComboboxGroup>
>;

export function ComboboxGroup({ className, ...props }: ComboboxGroupProps) {
  return <UiComboboxGroup {...props} className={cx(styles.group, className)} />;
}

export type ComboboxGroupLabelProps = StyledProps<
  ComponentProps<typeof UiComboboxGroupLabel>
>;

export function ComboboxGroupLabel({
  className,
  ...props
}: ComboboxGroupLabelProps) {
  return (
    <UiComboboxGroupLabel
      {...props}
      className={cx(styles.groupLabel, className)}
    />
  );
}

export type ComboboxEmptyProps = StyledProps<
  ComponentProps<typeof UiComboboxEmpty>
>;

export function ComboboxEmpty({ className, ...props }: ComboboxEmptyProps) {
  return <UiComboboxEmpty {...props} className={cx(styles.empty, className)} />;
}

export type ComboboxItemProps<T = string> = StyledProps<
  ComponentProps<typeof UiComboboxItem<T>>
> & {
  leading?: ReactNode;
  trailing?: ReactNode;
  variant?: "single" | "multiple" | "action";
};

export function ComboboxItem<T = string>({
  className,
  label,
  leading,
  trailing,
  children,
  variant = "single",
  ...props
}: ComboboxItemProps<T>) {
  return (
    <UiComboboxItem<T>
      {...props}
      label={label}
      className={cx(styles.item, className)}
      data-variant={variant}
    >
      {(state) => (
        <>
          {variant === "multiple" && (
            <ComboboxItemIndicator variant="checkbox" />
          )}
          {leading}
          <span className={styles.itemLabel} title={label}>
            {typeof children === "function"
              ? children(state)
              : (children ?? label)}
          </span>
          {trailing}
          {variant === "single" && <ComboboxItemIndicator />}
        </>
      )}
    </UiComboboxItem>
  );
}

export type ComboboxItemIndicatorProps = StyledProps<
  ComponentProps<typeof UiComboboxItemIndicator>
> & {
  variant?: "check" | "checkbox";
};

export function ComboboxItemIndicator({
  className,
  variant = "check",
  children = <Icon icon={Check} />,
  ...props
}: ComboboxItemIndicatorProps) {
  return (
    <UiComboboxItemIndicator
      keepMounted
      {...props}
      className={cx(styles.indicator, className)}
      data-variant={variant}
    >
      {children}
    </UiComboboxItemIndicator>
  );
}

export type ComboboxChipsProps = StyledProps<
  ComponentProps<typeof UiComboboxChips>
>;

export function ComboboxChips({ className, ...props }: ComboboxChipsProps) {
  return <UiComboboxChips {...props} className={cx(styles.chips, className)} />;
}

export type ComboboxChipProps<T = string> = StyledProps<
  ComponentProps<typeof UiComboboxChip<T>>
>;

export function ComboboxChip<T = string>({
  className,
  ...props
}: ComboboxChipProps<T>) {
  return (
    <UiComboboxChip<T> {...props} className={cx(styles.chip, className)} />
  );
}

export type ComboboxChipRemoveProps = StyledProps<
  ComponentProps<typeof UiComboboxChipRemove>
>;

export function ComboboxChipRemove({
  className,
  children = <Icon icon={X} className={styles.removeIcon} />,
  ...props
}: ComboboxChipRemoveProps) {
  return (
    <UiComboboxChipRemove
      {...props}
      className={cx(styles.chipRemove, className)}
    >
      {children}
    </UiComboboxChipRemove>
  );
}
