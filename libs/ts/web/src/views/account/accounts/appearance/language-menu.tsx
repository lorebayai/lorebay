"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Menu,
  MenuContent,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { ChevronDown, Globe } from "lucide-react";
import type { LanguageOption } from "./language-form";
import styles from "./language-menu.module.css";

export function LanguageMenu({
  options,
  selected,
  onSelect,
  pending = false,
  offline = false,
  refusal,
  side = "top",
  align = "center",
}: {
  options: readonly LanguageOption[];
  selected: string;
  onSelect: (language: string) => void;
  pending?: boolean;
  offline?: boolean;
  refusal?: string;
  side?: "top" | "bottom";
  align?: "start" | "center" | "end";
}) {
  const t = useTranslations();
  if (options.length < 2) return null;

  const active = options.find(({ tag }) => tag === selected);
  const currentLabel =
    active?.name ?? t("web.account.appearance.automaticLanguage");

  return (
    <div className={styles.root}>
      <Menu>
        <MenuTrigger
          render={
            <Button
              variant="ghost"
              size="sm"
              className={styles.trigger}
              leadingIcon={Globe}
              trailingIcon={ChevronDown}
              disabled={offline || pending}
              loading={pending}
              aria-label={`${t("web.account.appearance.language")}: ${currentLabel}`}
            />
          }
        >
          <span lang={active?.tag}>{currentLabel}</span>
        </MenuTrigger>
        <MenuContent side={side} align={align} variant="compact">
          <MenuRadioGroup
            value={active ? active.tag : ""}
            onValueChange={(value) => {
              if (!offline && !pending) onSelect(value);
            }}
          >
            <MenuRadioItem value="" closeOnSelect>
              {t("web.account.appearance.automaticLanguage")}
              <MenuItemIndicator keepMounted />
            </MenuRadioItem>
            {options.map(({ tag, name }) => (
              <MenuRadioItem key={tag} value={tag} lang={tag} closeOnSelect>
                {name}
                <MenuItemIndicator keepMounted />
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuContent>
      </Menu>
      {refusal && (
        <Notice tone="warning" role="status">
          {refusal}
        </Notice>
      )}
    </div>
  );
}
