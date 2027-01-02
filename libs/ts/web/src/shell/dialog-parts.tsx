"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { IconButton } from "@lorebay/ui/icon-button";
import {
  Select,
  SelectContent,
  SelectEmpty,
  SelectInput,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { ArrowLeft } from "lucide-react";
import { Fragment, useRef, type ReactNode } from "react";
import styles from "./dialog-parts.module.css";

export function EmailAddress({ address }: { address: string }) {
  return (
    <bdi>
      {address.split(/(?<=[@.\-])/u).map((part, index) => (
        <Fragment key={index}>
          {index > 0 && <wbr />}
          {part}
        </Fragment>
      ))}
    </bdi>
  );
}

export function Choice<Value extends string>({
  label,
  value,
  choices,
  onChange,
  wide,
  phone,
  search,
  named,
}: {
  label: string;
  value: Value;
  choices: readonly { value: Value; label: string }[];
  onChange: (value: Value) => void;
  wide?: boolean;
  phone?: boolean;
  /** Names a search field above the choices, for a long list. */
  search?: string;
  /** Shows the label before the chosen value. */
  named?: boolean;
}) {
  const t = useTranslations();
  const selected = choices.find((choice) => choice.value === value);
  return (
    <Select<Value | string>
      value={value}
      presentation={phone ? "sheet" : "auto"}
      onValueChange={(next) => {
        const choice = choices.find((item) => item.value === next);
        if (choice) onChange(choice.value);
      }}
    >
      <SelectTrigger
        aria-label={selected ? `${label}, ${selected.label}` : label}
        wrap={wide}
        className={styles.choice}
        data-phone={phone || undefined}
        data-wide={wide || undefined}
      >
        <SelectValue
          className={
            named && search && !wide && !phone ? styles.choiceValue : undefined
          }
        >
          {named && selected ? `${label}: ${selected.label}` : selected?.label}
        </SelectValue>
      </SelectTrigger>
      <SelectContent
        sheetTitle={phone ? label : undefined}
        variant={search ? "search" : undefined}
        wrap={Boolean(search)}
      >
        {search && <SelectInput aria-label={search} placeholder={search} />}
        <SelectList aria-label={search ? label : undefined}>
          {choices.map((choice) => (
            <SelectItem
              key={choice.value}
              value={choice.value}
              label={search ? choice.label : undefined}
            >
              {choice.label}
            </SelectItem>
          ))}
        </SelectList>
        {search && (
          <SelectEmpty>{t("web.shell.dialogParts.noMatches")}</SelectEmpty>
        )}
      </SelectContent>
    </Select>
  );
}

export function ActionDialog({
  title,
  backLabel,
  children,
  beforeFooter,
  actions,
  phone,
  full,
  scrollFade,
  hideClose,
  hideDefaultDone,
  onClose,
  finalFocus,
  appearance,
  className,
  description,
  open = true,
  onOpenChangeComplete,
}: {
  title: ReactNode;
  backLabel: string;
  children: ReactNode;
  beforeFooter?: ReactNode;
  actions?: ReactNode;
  phone: boolean;
  full?: boolean;
  scrollFade?: boolean;
  hideClose?: boolean;
  hideDefaultDone?: boolean;
  onClose: () => void;
  finalFocus?: () => HTMLElement | null;
  appearance?: "form";
  className?: string;
  description?: ReactNode;
  open?: boolean;
  onOpenChangeComplete?: (open: boolean) => void;
}) {
  const fullPanel = phone && full;
  const origin = useRef<HTMLElement | null>(
    typeof document !== "undefined" &&
      document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );
  return (
    <Dialog
      key={phone && !full ? "sheet" : "dialog"}
      open={open}
      onOpenChangeComplete={onOpenChangeComplete}
      presentation={phone && !full ? "sheet" : "dialog"}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        className={className}
        inert={!open}
        data-phone={phone || undefined}
        layout={fullPanel ? "full" : (appearance ?? "divided")}
        initialFocus="content"
        finalFocus={
          finalFocus ??
          (() => (origin.current?.isConnected ? origin.current : null))
        }
      >
        <DialogHeader leadingAction={fullPanel}>
          {fullPanel && (
            <IconButton label={backLabel} icon={ArrowLeft} onClick={onClose} />
          )}
          <DialogTitle>{title}</DialogTitle>
          {!fullPanel && !hideClose && <DialogClose />}
        </DialogHeader>
        {(description || children) && (
          <DialogBody scrollFade={scrollFade}>
            {description && (
              <DialogDescription>{description}</DialogDescription>
            )}
            {children}
          </DialogBody>
        )}
        {beforeFooter}
        {actions ? (
          <DialogFooter>{actions}</DialogFooter>
        ) : (
          phone &&
          !full &&
          !hideDefaultDone && (
            <DialogFooter>
              <DialogDone />
            </DialogFooter>
          )
        )}
      </DialogContent>
    </Dialog>
  );
}

export function DialogCancel({
  onClick,
  phone,
  variant = "ghost",
}: {
  onClick: () => void;
  phone: boolean;
  variant?: "ghost" | "secondary";
}) {
  const t = useTranslations();
  return (
    <Button size={phone ? "touch" : "lg"} variant={variant} onClick={onClick}>
      {t("web.shell.dialogParts.cancel")}
    </Button>
  );
}

export function DialogDone({
  onClick,
  phone = true,
  variant = "primary",
}: {
  onClick?: () => void;
  phone?: boolean;
  variant?: "primary" | "ghost";
}) {
  const t = useTranslations();
  return (
    <DialogClose
      render={
        <Button
          size={phone ? "touch" : "lg"}
          variant={variant}
          onClick={onClick}
        />
      }
    >
      {t("web.shell.dialogParts.done")}
    </DialogClose>
  );
}
