"use client";

import {
  Select as UiSelect,
  SelectContent as UiSelectContent,
  SelectEmpty as UiSelectEmpty,
  SelectGroup as UiSelectGroup,
  SelectGroupLabel as UiSelectGroupLabel,
  SelectInput as UiSelectInput,
  SelectItem as UiSelectItem,
  SelectItemIndicator as UiSelectItemIndicator,
  SelectLabel as UiSelectLabel,
  SelectList as UiSelectList,
  SelectSeparator as UiSelectSeparator,
  SelectTrigger as UiSelectTrigger,
  SelectValue as UiSelectValue,
  type SelectProps as UiSelectProps,
} from "@ui-sdk/react/select";
import { Check, ChevronDown, ChevronsUpDown, Search } from "lucide-react";
import {
  createContext,
  type ComponentProps,
  type ReactNode,
  useContext,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { matchesFoldedText } from "../../format/search-text";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import styles from "./select.module.css";

export type SelectProps<T = string> = UiSelectProps<T>;

const SelectMotion = createContext<"instant" | "fade" | undefined>(undefined);

const matchFoldedLabel = (
  item: { label: string; keywords?: readonly string[] },
  query: string,
) =>
  matchesFoldedText(item.label, query) ||
  (item.keywords?.some((keyword) => matchesFoldedText(keyword, query)) ??
    false);

export function Select<T = string>({
  presentation = "auto",
  loop = true,
  filter,
  onOpenChange,
  onOpenChangeComplete,
  ...props
}: SelectProps<T>) {
  const [motion, setMotion] = useState<"instant" | "fade">();

  return (
    <SelectMotion.Provider value={motion}>
      <UiSelect
        {...props}
        presentation={presentation}
        loop={loop}
        filter={filter ?? matchFoldedLabel}
        onOpenChange={(open, details) => {
          onOpenChange?.(open, details);
          if (details.canceled) return;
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
          setMotion(undefined);
          onOpenChangeComplete?.(open);
        }}
      />
    </SelectMotion.Provider>
  );
}

export type SelectLabelProps = Omit<
  ComponentProps<typeof UiSelectLabel>,
  "className"
> & { className?: string };

export function SelectLabel({ className, ...props }: SelectLabelProps) {
  return <UiSelectLabel {...props} className={cx(styles.label, className)} />;
}

export type SelectTriggerProps = Omit<
  ComponentProps<typeof UiSelectTrigger>,
  "className"
> & {
  className?: string;
  variant?: "field" | "row" | "title";
  leading?: ReactNode;
  size?: "lg";
  wrap?: boolean;
};

export function SelectTrigger({
  className,
  children = <SelectValue />,
  variant = "field",
  leading,
  size,
  wrap,
  ...props
}: SelectTriggerProps) {
  return (
    <UiSelectTrigger
      {...props}
      className={cx(styles.trigger, className)}
      data-variant={variant}
      data-size={size}
      data-wrap={wrap || undefined}
    >
      {(state) => (
        <>
          {leading != null && (
            <span className={styles.leading} aria-hidden="true">
              {leading}
            </span>
          )}
          {typeof children === "function" ? children(state) : children}
          {/* A word joiner keeps the chevron on the value's last line. */}
          {variant === "title" && <span aria-hidden="true">{"\u2060"}</span>}
          <Icon
            icon={variant === "field" ? ChevronsUpDown : ChevronDown}
            className={styles.chevron}
          />
        </>
      )}
    </UiSelectTrigger>
  );
}

export type NativeSelectProps = Omit<
  ComponentProps<"select">,
  "ref" | "defaultValue"
> & {
  defaultValue: string;
  /** Receives a choice made before the page's script ran. */
  onPicked?: (value: string) => void;
};

/** The browser's own select on the `lg` field trigger, for a form that works without script. */
export function NativeSelect({
  className,
  onPicked,
  ...props
}: NativeSelectProps) {
  const select = useRef<HTMLSelectElement>(null);
  const reportPick = useEffectEvent(() => {
    if (select.current && select.current.value !== props.defaultValue)
      onPicked?.(select.current.value);
  });
  // The page swaps in its styled control right after hydration, so report before that.
  useLayoutEffect(() => {
    reportPick();
  }, []);

  return (
    <span className={styles.native}>
      <select
        {...props}
        ref={select}
        className={cx(styles.trigger, className)}
        data-variant="field"
        data-size="lg"
      />
      <Icon icon={ChevronsUpDown} className={styles.chevron} />
    </span>
  );
}

export type SelectValueProps = Omit<
  ComponentProps<typeof UiSelectValue>,
  "className"
> & { className?: string };

export function SelectValue({ className, ...props }: SelectValueProps) {
  return <UiSelectValue {...props} className={cx(styles.value, className)} />;
}

export type SelectContentProps = Omit<
  ComponentProps<typeof UiSelectContent>,
  "className"
> & {
  className?: string;
  variant?: "choices" | "search";
  size?: "lg";
  /** Long options wrap instead of ending in an ellipsis. */
  wrap?: boolean;
  sheetTitle?: ReactNode;
};

export function SelectContent({
  align = "start",
  alignItemWithTrigger = false,
  sideOffset = 6,
  variant = "choices",
  size,
  wrap,
  sheetTitle,
  className,
  children,
  ...props
}: SelectContentProps) {
  const motion = useContext(SelectMotion);
  const options = children ?? <SelectList />;
  return (
    <UiSelectContent
      {...props}
      align={align}
      alignItemWithTrigger={alignItemWithTrigger}
      sideOffset={sideOffset}
      data-variant={variant}
      data-size={size}
      data-wrap={wrap || undefined}
      data-select-motion={motion}
      className={cx(styles.content, className)}
    >
      {sheetTitle == null
        ? options
        : (state) => (
            <>
              {state.presentation === "sheet" && (
                <div className={styles.sheetTitle}>{sheetTitle}</div>
              )}
              {typeof options === "function" ? options(state) : options}
            </>
          )}
    </UiSelectContent>
  );
}

export type SelectInputProps = Omit<
  ComponentProps<typeof UiSelectInput>,
  "className"
> & { className?: string };

export function SelectInput({ className, ...props }: SelectInputProps) {
  return (
    <label className={styles.search}>
      <Icon icon={Search} className={styles.searchIcon} />
      <UiSelectInput
        autoComplete="off"
        spellCheck={false}
        enterKeyHint="done"
        {...props}
        className={cx(styles.input, className)}
      />
    </label>
  );
}

export type SelectListProps = Omit<
  ComponentProps<typeof UiSelectList>,
  "className"
> & { className?: string };

export function SelectList({ className, ...props }: SelectListProps) {
  return <UiSelectList {...props} className={cx(styles.list, className)} />;
}

export type SelectEmptyProps = Omit<
  ComponentProps<typeof UiSelectEmpty>,
  "className"
> & { className?: string };

export function SelectEmpty({ className, ...props }: SelectEmptyProps) {
  return <UiSelectEmpty {...props} className={cx(styles.empty, className)} />;
}

export type SelectItemProps<T = string> = Omit<
  ComponentProps<typeof UiSelectItem<T>>,
  "className"
> & { className?: string; description?: string; hint?: string };

export function SelectItem<T = string>({
  className,
  description,
  hint,
  children,
  label,
  "aria-label": name = label,
  "aria-describedby": describedBy,
  ...props
}: SelectItemProps<T>) {
  const descriptionId = useId();
  const descriptionIds = description
    ? cx(describedBy, descriptionId)
    : describedBy;

  return (
    <UiSelectItem<T>
      {...props}
      aria-describedby={descriptionIds}
      aria-label={name}
      label={label}
      className={cx(styles.item, className)}
      data-variant={description ? "described" : "plain"}
    >
      {(state) => {
        const text =
          typeof children === "function"
            ? children(state)
            : (children ?? label);
        return (
          <>
            {description ? (
              <span className={styles.itemText}>
                <span>{text}</span>
                <span className={styles.description} id={descriptionId}>
                  {description}
                </span>
              </span>
            ) : (
              <span className={styles.itemLabel} title={label}>
                {text}
              </span>
            )}
            {hint && <span className={styles.hint}>{hint}</span>}
            <SelectItemIndicator />
          </>
        );
      }}
    </UiSelectItem>
  );
}

export type SelectItemIndicatorProps = Omit<
  ComponentProps<typeof UiSelectItemIndicator>,
  "className"
> & { className?: string };

export function SelectItemIndicator({
  children = <Icon icon={Check} />,
  className,
  ...props
}: SelectItemIndicatorProps) {
  return (
    <UiSelectItemIndicator
      keepMounted
      {...props}
      className={cx(styles.indicator, className)}
    >
      {children}
    </UiSelectItemIndicator>
  );
}

export type SelectGroupProps = Omit<
  ComponentProps<typeof UiSelectGroup>,
  "className"
> & { className?: string };

export function SelectGroup({ className, ...props }: SelectGroupProps) {
  return <UiSelectGroup {...props} className={cx(styles.group, className)} />;
}

export type SelectGroupLabelProps = Omit<
  ComponentProps<typeof UiSelectGroupLabel>,
  "className"
> & { className?: string };

export function SelectGroupLabel({
  className,
  ...props
}: SelectGroupLabelProps) {
  return (
    <UiSelectGroupLabel
      {...props}
      className={cx(styles.groupLabel, className)}
    />
  );
}

export type SelectSeparatorProps = Omit<
  ComponentProps<typeof UiSelectSeparator>,
  "className"
> & { className?: string };

export function SelectSeparator({ className, ...props }: SelectSeparatorProps) {
  return (
    <UiSelectSeparator {...props} className={cx(styles.separator, className)} />
  );
}
