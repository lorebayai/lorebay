"use client";

import { useTranslations } from "#translator";
import { ChevronDown, ChevronRight, SlidersHorizontal } from "lucide-react";
import { useRef, useState } from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { DrawerClose } from "../../primitives/drawer";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "../../primitives/menu";
import { RadioGroup, RadioOption } from "../../primitives/radio-group";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import { SwitchRow } from "../../primitives/switch";
import { cx } from "../../styles/cx";
import { PhoneSheet, PhoneSheetContent } from "../phone-sheet";
import styles from "./display-menu.module.css";

export type DisplayChoiceOption = {
  id: string;
  label: string;
  count?: number;
};

export type DisplayChoiceGroup = {
  options: readonly DisplayChoiceOption[];
  value: string;
  onChange: (id: string) => void;
};

export type DisplayFact = {
  id: string;
  label: string;
  shown: boolean;
};

export type DisplayMenuProps = {
  presentation: "popover" | "sheet";
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  defaultOpen?: boolean;
  finalFocus?: () => HTMLElement | null;
  views?: DisplayChoiceGroup;
  groups?: DisplayChoiceGroup;
  sorts?: DisplayChoiceGroup;
  alsoShow?: DisplayChoiceGroup;
  facts?: readonly DisplayFact[];
  onFactChange?: (id: string, shown: boolean) => void;
  changed: boolean;
  onReset: () => void;
  triggerLabel?: string;
  className?: string;
};

function selectedLabel(group: DisplayChoiceGroup | undefined) {
  return (
    group?.options.find((option) => option.id === group.value)?.label ?? ""
  );
}

function optionText(option: DisplayChoiceOption) {
  return option.count !== undefined
    ? `${option.label} ${String(option.count)}`
    : option.label;
}

export function DisplayMenu({
  presentation,
  open,
  onOpenChange,
  defaultOpen,
  finalFocus,
  views,
  groups,
  sorts,
  alsoShow,
  facts,
  onFactChange,
  changed,
  onReset,
  triggerLabel,
  className,
}: DisplayMenuProps) {
  const t = useTranslations();
  const [groupOpen, setGroupOpen] = useState(false);
  const [sortOpen, setSortOpen] = useState(false);
  const doneRef = useRef<HTMLButtonElement>(null);
  const title = triggerLabel ?? t("ui.patterns.displayMenu.trigger");
  const showViews = Boolean(views && views.options.length >= 2);
  const showGroups = Boolean(groups && groups.options.length > 0);
  const showSorts = Boolean(sorts && sorts.options.length > 0);
  const showAlsoShow = Boolean(alsoShow && alsoShow.options.length > 0);
  const showFacts = Boolean(facts && facts.length > 0);

  if (presentation === "sheet") {
    return (
      <PhoneSheet
        open={open}
        defaultOpen={defaultOpen}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) {
            setGroupOpen(false);
            setSortOpen(false);
          }
          onOpenChange?.(nextOpen);
        }}
      >
        <PhoneSheetContent
          variant="question"
          initialFocus="content"
          finalFocus={finalFocus}
          title={title}
          titleAction={
            <DrawerClose
              ref={doneRef}
              className={styles.sheetDone}
              render={<Button variant="ghost" size="sm" />}
            >
              {t("ui.patterns.displayMenu.done")}
            </DrawerClose>
          }
          className={cx(styles.sheet, className)}
          detail={
            <div className={styles.sheetBody} data-drawer-no-drag="">
              {showViews && views && (
                <fieldset className={styles.sheetField}>
                  <legend className={styles.sheetLabel}>
                    {t("ui.patterns.displayMenu.view")}
                  </legend>
                  <RadioGroup
                    aria-label={t("ui.patterns.displayMenu.view")}
                    size="phone"
                    value={views.value}
                    onValueChange={(value) => {
                      if (typeof value === "string") views.onChange(value);
                    }}
                  >
                    {views.options.map((option) => (
                      <RadioOption
                        key={option.id}
                        value={option.id}
                        label={optionText(option)}
                      />
                    ))}
                  </RadioGroup>
                </fieldset>
              )}
              {showGroups && groups && (
                <div className={styles.sheetSection}>
                  <button
                    type="button"
                    className={styles.sheetDisclosure}
                    aria-expanded={groupOpen}
                    onClick={() => {
                      setGroupOpen((current) => !current);
                    }}
                  >
                    <span>{t("ui.patterns.displayMenu.group")}</span>
                    <span className={styles.choiceEnd}>
                      <span className={styles.choiceValue}>
                        {selectedLabel(groups)}
                      </span>
                      <Icon
                        icon={groupOpen ? ChevronDown : ChevronRight}
                        className={cx(
                          styles.chevron,
                          !groupOpen && styles.chevronForward,
                        )}
                      />
                    </span>
                  </button>
                  {groupOpen && (
                    <RadioGroup
                      aria-label={t("ui.patterns.displayMenu.group")}
                      size="phone"
                      value={groups.value}
                      onValueChange={(value) => {
                        if (typeof value === "string") groups.onChange(value);
                      }}
                    >
                      {groups.options.map((option) => (
                        <RadioOption
                          key={option.id}
                          value={option.id}
                          label={optionText(option)}
                        />
                      ))}
                    </RadioGroup>
                  )}
                </div>
              )}
              {showSorts && sorts && (
                <div className={styles.sheetSection}>
                  <button
                    type="button"
                    className={styles.sheetDisclosure}
                    aria-expanded={sortOpen}
                    onClick={() => {
                      setSortOpen((current) => !current);
                    }}
                  >
                    <span>{t("ui.patterns.displayMenu.sort")}</span>
                    <span className={styles.choiceEnd}>
                      <span className={styles.choiceValue}>
                        {selectedLabel(sorts)}
                      </span>
                      <Icon
                        icon={sortOpen ? ChevronDown : ChevronRight}
                        className={cx(
                          styles.chevron,
                          !sortOpen && styles.chevronForward,
                        )}
                      />
                    </span>
                  </button>
                  {sortOpen && (
                    <RadioGroup
                      aria-label={t("ui.patterns.displayMenu.sort")}
                      size="phone"
                      value={sorts.value}
                      onValueChange={(value) => {
                        if (typeof value === "string") sorts.onChange(value);
                      }}
                    >
                      {sorts.options.map((option) => (
                        <RadioOption
                          key={option.id}
                          value={option.id}
                          label={optionText(option)}
                        />
                      ))}
                    </RadioGroup>
                  )}
                </div>
              )}
              {showAlsoShow && alsoShow && (
                <fieldset className={styles.sheetField}>
                  <legend className={styles.sheetLabel}>
                    {t("ui.patterns.displayMenu.alsoShow")}
                  </legend>
                  <RadioGroup
                    aria-label={t("ui.patterns.displayMenu.alsoShow")}
                    size="phone"
                    value={alsoShow.value}
                    onValueChange={(value) => {
                      if (typeof value === "string") alsoShow.onChange(value);
                    }}
                  >
                    {alsoShow.options.map((option) => (
                      <RadioOption
                        key={option.id}
                        value={option.id}
                        label={optionText(option)}
                      />
                    ))}
                  </RadioGroup>
                </fieldset>
              )}
              {showFacts && facts && (
                <fieldset className={styles.sheetField}>
                  <legend className={styles.sheetLabel}>
                    {t("ui.patterns.displayMenu.show")}
                  </legend>
                  <div className={styles.switchList}>
                    {facts.map((fact) => (
                      <SwitchRow
                        key={fact.id}
                        variant="phone"
                        label={fact.label}
                        switchProps={{
                          checked: fact.shown,
                          onCheckedChange: (checked) => {
                            onFactChange?.(fact.id, checked);
                          },
                        }}
                      />
                    ))}
                  </div>
                </fieldset>
              )}
              {changed && (
                <div className={styles.sheetReset}>
                  <Button
                    variant="ghost"
                    size="touch"
                    className={styles.resetButton}
                    onClick={() => {
                      doneRef.current?.focus();
                      onReset();
                    }}
                  >
                    {t("ui.patterns.displayMenu.reset")}
                  </Button>
                </div>
              )}
            </div>
          }
        >
          {null}
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  return (
    <Menu
      presentation="popover"
      open={open}
      defaultOpen={defaultOpen}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) {
          setGroupOpen(false);
          setSortOpen(false);
        }
        onOpenChange?.(nextOpen);
      }}
    >
      <MenuTrigger
        render={
          <Button
            size="md"
            variant="secondary"
            leadingIcon={SlidersHorizontal}
            data-changed={changed || undefined}
            className={cx(styles.trigger, className)}
          />
        }
      >
        {title}
      </MenuTrigger>
      <MenuContent align="end" aria-label={title} className={styles.content}>
        {showViews && views && (
          <div className={styles.viewSection}>
            <span className={styles.sectionLabel}>
              {t("ui.patterns.displayMenu.view")}
            </span>
            <SegmentedControl
              aria-label={t("ui.patterns.displayMenu.view")}
              value={views.value}
              onValueChange={(value) => {
                if (typeof value === "string") views.onChange(value);
              }}
              className={styles.viewControl}
            >
              <SegmentedControlIndicator />
              {views.options.map((option) => (
                <SegmentedControlItem key={option.id} value={option.id}>
                  {optionText(option)}
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
          </div>
        )}
        {showViews && (showGroups || showSorts || showFacts || changed) && (
          <MenuSeparator />
        )}
        {showGroups && groups && (
          <MenuGroup>
            <MenuItem
              closeOnSelect={false}
              aria-expanded={groupOpen}
              className={styles.disclosureItem}
              onSelect={() => {
                setGroupOpen((current) => !current);
              }}
            >
              <span>{t("ui.patterns.displayMenu.group")}</span>
              <span className={styles.choiceEnd}>
                <span className={styles.choiceValue}>
                  {selectedLabel(groups)}
                </span>
                <Icon
                  icon={groupOpen ? ChevronDown : ChevronRight}
                  className={cx(
                    styles.chevron,
                    !groupOpen && styles.chevronForward,
                  )}
                />
              </span>
            </MenuItem>
            {groupOpen && (
              <MenuRadioGroup
                name="display-group"
                value={groups.value}
                onValueChange={(value) => {
                  groups.onChange(value);
                }}
              >
                {groups.options.map((option) => (
                  <MenuRadioItem
                    key={option.id}
                    value={option.id}
                    closeOnSelect={false}
                    className={styles.nestedItem}
                  >
                    {optionText(option)}
                    <MenuItemIndicator />
                  </MenuRadioItem>
                ))}
              </MenuRadioGroup>
            )}
          </MenuGroup>
        )}
        {showSorts && sorts && (
          <MenuGroup>
            <MenuItem
              closeOnSelect={false}
              aria-expanded={sortOpen}
              className={styles.disclosureItem}
              onSelect={() => {
                setSortOpen((current) => !current);
              }}
            >
              <span>{t("ui.patterns.displayMenu.sort")}</span>
              <span className={styles.choiceEnd}>
                <span className={styles.choiceValue}>
                  {selectedLabel(sorts)}
                </span>
                <Icon
                  icon={sortOpen ? ChevronDown : ChevronRight}
                  className={cx(
                    styles.chevron,
                    !sortOpen && styles.chevronForward,
                  )}
                />
              </span>
            </MenuItem>
            {sortOpen && (
              <MenuRadioGroup
                name="display-sort"
                value={sorts.value}
                onValueChange={(value) => {
                  sorts.onChange(value);
                }}
              >
                {sorts.options.map((option) => (
                  <MenuRadioItem
                    key={option.id}
                    value={option.id}
                    closeOnSelect={false}
                    className={styles.nestedItem}
                  >
                    {optionText(option)}
                    <MenuItemIndicator />
                  </MenuRadioItem>
                ))}
              </MenuRadioGroup>
            )}
          </MenuGroup>
        )}
        {(showGroups || showSorts) && (showFacts || changed) && (
          <MenuSeparator />
        )}
        {showFacts && facts && (
          <MenuGroup>
            <MenuGroupLabel>{t("ui.patterns.displayMenu.show")}</MenuGroupLabel>
            {facts.map((fact) => (
              <MenuCheckboxItem
                key={fact.id}
                value={fact.id}
                checked={fact.shown}
                closeOnSelect={false}
                onCheckedChange={(checked) => {
                  onFactChange?.(fact.id, checked);
                }}
              >
                {fact.label}
                <MenuItemIndicator />
              </MenuCheckboxItem>
            ))}
          </MenuGroup>
        )}
        {showFacts && changed && <MenuSeparator />}
        {changed && (
          <MenuItem
            onSelect={() => {
              onReset();
            }}
          >
            {t("ui.patterns.displayMenu.reset")}
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
}
