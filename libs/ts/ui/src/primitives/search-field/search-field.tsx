"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Search, X } from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  type FocusEvent,
  type RefObject,
} from "react";
import { Icon } from "../../icon";
import { partClassName } from "../../styles/part-class-name";
import { Input, type InputProps } from "../input";
import { Kbd } from "../kbd";
import styles from "./search-field.module.css";

const dialogs = 'dialog, [role="dialog"], [role="alertdialog"]';

export type SearchFieldScope = {
  label: string;
  removeLabel?: string;
  onRemove?: () => void;
};

export type SearchFieldProps = Omit<PartProps<"div">, "children"> & {
  label: string;
  placeholder?: string;
  value: string;
  onValueChange: (value: string) => void;
  variant?: "list" | "scoped" | "phone";
  scope?: SearchFieldScope;
  /** Owns the slash shortcut while focus is in this region. */
  shortcutScope?: RefObject<HTMLElement | null>;
  /** Shows the slash shortcut hint when the shell handles the key. */
  showShortcutHint?: boolean;
  inputRef?: RefObject<HTMLInputElement | null>;
  onCancel?: () => void;
  /** Names the clear button. */
  clearLabel?: string;
  /** The phone variant's Cancel button text. */
  cancelLabel?: string;
  disabled?: boolean;
  name?: InputProps["name"];
};

export function SearchField({
  label,
  placeholder,
  value,
  onValueChange,
  variant = "list",
  scope,
  shortcutScope,
  showShortcutHint = false,
  inputRef,
  onCancel,
  clearLabel,
  cancelLabel,
  disabled,
  name,
  render,
  className,
  ...props
}: SearchFieldProps) {
  const t = useTranslations();
  const clearText = clearLabel ?? t("ui.primitives.searchField.clear");
  const cancelText = cancelLabel ?? t("ui.primitives.searchField.cancel");
  const localInput = useRef<HTMLInputElement>(null);
  const input = inputRef ?? localInput;
  const fieldRef = useRef<HTMLDivElement>(null);
  const [focused, setFocused] = useState(false);
  const phone = variant === "phone";
  const hasShortcut = variant === "list" && !!shortcutScope && !disabled;
  const showsHint =
    variant === "list" && (hasShortcut || showShortcutHint) && !disabled;
  const focus = () => input.current?.focus({ preventScroll: true });

  useEffect(() => {
    if (!hasShortcut) return;
    const region = shortcutScope.current;
    if (!region) return;

    function jumpToSearch(event: KeyboardEvent) {
      const target = event.composedPath()[0];
      const field = input.current;
      if (
        event.defaultPrevented ||
        event.key !== "/" ||
        event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        event.shiftKey ||
        event.isComposing ||
        event.repeat ||
        !field ||
        !(target instanceof HTMLElement) ||
        target.isContentEditable ||
        target.closest(
          'input, textarea, select, [role="textbox"], [role="searchbox"]',
        ) ||
        target.closest(dialogs) !== field.closest(dialogs) ||
        !field.getClientRects().length
      )
        return;

      field.focus({ preventScroll: true });
      if (field.ownerDocument.activeElement !== field) return;
      event.preventDefault();
      field.select();
    }

    // A scoped keydown runs before the CommandPalette's document listener.
    region.addEventListener("keydown", jumpToSearch);
    return () => {
      region.removeEventListener("keydown", jumpToSearch);
    };
  }, [hasShortcut, input, shortcutScope]);

  const clear = () => {
    onValueChange("");
    focus();
  };

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "data-variant": variant,
        onBlur: (event: FocusEvent<HTMLDivElement>) => {
          if (!event.currentTarget.contains(event.relatedTarget))
            setFocused(false);
        },
        children: (
          <>
            <div
              ref={fieldRef}
              className={styles.field}
              role="search"
              aria-label={label}
              tabIndex={phone ? -1 : undefined}
              onPointerDown={(event) => {
                if (
                  !disabled &&
                  event.target instanceof Element &&
                  !event.target.closest("input, button")
                ) {
                  event.preventDefault();
                  focus();
                }
              }}
            >
              <Icon icon={Search} className={styles.searchIcon} />
              <Input
                dir="auto"
                ref={input}
                className={styles.input}
                type="search"
                name={name}
                aria-label={label}
                aria-keyshortcuts={showsHint ? "/" : undefined}
                placeholder={placeholder}
                autoComplete="off"
                spellCheck={false}
                enterKeyHint="search"
                value={value}
                disabled={disabled}
                onValueChange={onValueChange}
                onFocus={() => {
                  if (phone) setFocused(true);
                }}
                onKeyDown={(event) => {
                  if (
                    event.key !== "Escape" ||
                    event.nativeEvent.isComposing ||
                    phone
                  )
                    return;
                  if (value) {
                    event.preventDefault();
                    onValueChange("");
                  } else if (
                    variant === "list" &&
                    // In a dialog, Escape on an empty field is the dialog's to close it.
                    !event.currentTarget.closest(dialogs)
                  ) {
                    event.preventDefault();
                    event.currentTarget.blur();
                  }
                }}
              />
              {scope &&
                (scope.onRemove ? (
                  <span className={styles.scope}>
                    <span title={scope.label}>{scope.label}</span>
                    <button
                      className={styles.remove}
                      type="button"
                      aria-label={
                        scope.removeLabel ??
                        t("ui.primitives.searchField.removeScope", {
                          label: `\u2068${scope.label}\u2069`,
                        })
                      }
                      disabled={disabled}
                      onClick={() => {
                        scope.onRemove?.();
                        focus();
                      }}
                    >
                      <Icon icon={X} className={styles.removeIcon} />
                    </button>
                  </span>
                ) : (
                  <span className={styles.scopeLabel} title={scope.label}>
                    {scope.label}
                  </span>
                ))}
              {value ? (
                <button
                  className={styles.clear}
                  type="button"
                  aria-label={clearText}
                  disabled={disabled}
                  onClick={clear}
                >
                  <Icon icon={X} className={styles.clearIcon} />
                </button>
              ) : showsHint ? (
                <Kbd aria-hidden="true" className={styles.shortcut} hideOnTouch>
                  /
                </Kbd>
              ) : null}
            </div>
            {phone && !disabled && (focused || value) && (
              <button
                className={styles.cancel}
                type="button"
                onPointerDown={(event) => {
                  event.preventDefault();
                }}
                onClick={(event) => {
                  // Keep keyboard navigation by the field without refocusing the text input.
                  if (event.detail === 0)
                    fieldRef.current?.focus({ preventScroll: true });
                  onValueChange("");
                  input.current?.blur();
                  setFocused(false);
                  onCancel?.();
                }}
              >
                {cancelText}
              </button>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
