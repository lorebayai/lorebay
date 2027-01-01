"use client";

import { useTranslations } from "#translator";
import {
  ChevronDown,
  ChevronRight,
  ChevronUp,
  SlidersHorizontal,
  type LucideIcon,
} from "lucide-react";
import { useId, useRef, useState } from "react";
import { useFormats } from "../../format";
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
import { SwitchRow } from "../../primitives/switch";
import { cx } from "../../styles/cx";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../phone-sheet";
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

export type DisplayFilterGroup =
  | (DisplayChoiceGroup & {
      id: string;
      label: string;
      multiple?: false;
    })
  | {
      id: string;
      label: string;
      multiple: true;
      options: readonly DisplayChoiceOption[];
      values: readonly string[];
      onValuesChange: (values: string[]) => void;
    };

export type DisplayMenuProps = {
  presentation?: "popover" | "sheet";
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
  filters?: readonly DisplayFilterGroup[];
  onMarkAllRead?: () => void;
  markAllLabel?: string;
  markAllDisabled?: boolean;
  changed?: boolean;
  onReset?: () => void;
  triggerLabel?: string;
  triggerIcon?: LucideIcon | null;
  /** Shows an icon-only button on compact headers. */
  iconOnly?: boolean;
  className?: string;
};

function selectedLabel(group: DisplayChoiceGroup | undefined) {
  return (
    group?.options.find((option) => option.id === group.value)?.label ?? ""
  );
}

function selectedSummary(
  section:
    DisplayFilterGroup | (DisplayChoiceGroup & { id: string; label: string }),
  allLabel: string,
  formatList: (items: readonly string[]) => string,
) {
  if ("multiple" in section && section.multiple) {
    if (section.values.length === 0) return allLabel;
    const labels = section.values
      .map((id) => section.options.find((option) => option.id === id)?.label)
      .filter((label): label is string => Boolean(label));
    return labels.length > 0 ? formatList(labels) : allLabel;
  }
  return selectedLabel(section);
}

function toggleValue(values: readonly string[], id: string, checked: boolean) {
  return checked
    ? values.includes(id)
      ? [...values]
      : [...values, id]
    : values.filter((value) => value !== id);
}

function optionText(option: DisplayChoiceOption) {
  return option.count !== undefined
    ? `${option.label} ${String(option.count)}`
    : option.label;
}

export function DisplayMenu({
  presentation = "popover",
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
  filters = [],
  onMarkAllRead,
  markAllLabel,
  markAllDisabled = false,
  changed = false,
  onReset,
  triggerLabel,
  triggerIcon = SlidersHorizontal,
  iconOnly = false,
  className,
}: DisplayMenuProps) {
  const t = useTranslations();
  const format = useFormats();
  const formatList = (items: readonly string[]) => format.list(items, "comma");
  const [expanded, setExpanded] = useState<string>();
  const doneRef = useRef<HTMLButtonElement>(null);
  const id = useId();
  const title = triggerLabel ?? t("ui.patterns.displayMenu.trigger");
  const markAllText = markAllLabel ?? t("ui.patterns.displayMenu.markAllRead");
  const allLabel = t("ui.patterns.displayMenu.all");
  const triggerName =
    iconOnly && changed ? t("ui.patterns.displayMenu.triggerChanged") : title;
  const showViews = Boolean(views && views.options.length >= 2);
  const showAlsoShow = Boolean(alsoShow && alsoShow.options.length > 0);
  const showFacts = Boolean(facts && facts.length > 0);
  const sortSectionId = "display-sort";
  const sections: (
    | (DisplayChoiceGroup & { id: string; label: string; multiple?: false })
    | Extract<DisplayFilterGroup, { multiple: true }>
  )[] = [
    ...filters.map((filter) =>
      filter.multiple
        ? filter
        : {
            ...filter,
            options: [{ id: "__all__", label: allLabel }, ...filter.options],
          },
    ),
    ...(groups
      ? [
          {
            ...groups,
            id: "display-group",
            label: t("ui.patterns.displayMenu.group"),
          },
        ]
      : []),
    ...(sorts
      ? [
          {
            ...sorts,
            id: sortSectionId,
            label: t("ui.patterns.displayMenu.sort"),
          },
        ]
      : []),
  ].filter((section) => section.options.length > 0);
  const trigger = (
    <Button
      size={iconOnly ? "touch" : "md"}
      variant={iconOnly ? "ghost" : "secondary"}
      leadingIcon={triggerIcon ?? undefined}
      aria-label={triggerName}
      data-changed={changed || undefined}
      className={cx(styles.trigger, className)}
    >
      {!iconOnly && title}
    </Button>
  );

  function handleOpen(nextOpen: boolean) {
    if (!nextOpen) setExpanded(undefined);
    onOpenChange?.(nextOpen);
  }

  if (presentation === "sheet") {
    return (
      <PhoneSheet
        open={open}
        defaultOpen={defaultOpen}
        onOpenChange={handleOpen}
      >
        {iconOnly && <PhoneSheetTrigger render={trigger} />}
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
          className={className}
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
              {sections.map((section) => (
                <div key={section.id} className={styles.sheetSection}>
                  <button
                    type="button"
                    className={styles.sheetDisclosure}
                    aria-expanded={expanded === section.id}
                    aria-controls={
                      expanded === section.id
                        ? `${id}-${section.id}`
                        : undefined
                    }
                    onClick={() => {
                      setExpanded(
                        expanded === section.id ? undefined : section.id,
                      );
                    }}
                  >
                    <span>{section.label}</span>
                    <span className={styles.choiceEnd}>
                      <span className={styles.choiceValue}>
                        {selectedSummary(section, allLabel, formatList)}
                      </span>
                      <Icon
                        icon={
                          section.id === sortSectionId
                            ? expanded === section.id
                              ? ChevronUp
                              : ChevronDown
                            : expanded === section.id
                              ? ChevronDown
                              : ChevronRight
                        }
                        className={cx(
                          styles.chevron,
                          section.id !== sortSectionId &&
                            expanded !== section.id &&
                            styles.chevronForward,
                        )}
                      />
                    </span>
                  </button>
                  {expanded === section.id &&
                    (section.multiple ? (
                      <div
                        id={`${id}-${section.id}`}
                        role="group"
                        aria-label={section.label}
                        className={styles.switchList}
                      >
                        {section.options.map((option) => (
                          <SwitchRow
                            key={option.id}
                            variant="phone"
                            label={optionText(option)}
                            switchProps={{
                              checked: section.values.includes(option.id),
                              onCheckedChange: (checked) => {
                                section.onValuesChange(
                                  toggleValue(
                                    section.values,
                                    option.id,
                                    checked,
                                  ),
                                );
                              },
                            }}
                          />
                        ))}
                      </div>
                    ) : (
                      <RadioGroup
                        id={`${id}-${section.id}`}
                        aria-label={section.label}
                        size="phone"
                        value={section.value}
                        onValueChange={(value) => {
                          if (typeof value === "string")
                            section.onChange(value);
                        }}
                      >
                        {section.options.map((option) => (
                          <RadioOption
                            key={option.id}
                            value={option.id}
                            label={optionText(option)}
                          />
                        ))}
                      </RadioGroup>
                    ))}
                </div>
              ))}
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
              {onMarkAllRead && (
                <DrawerClose
                  render={
                    <Button
                      variant="ghost"
                      size="touch"
                      disabled={markAllDisabled}
                    />
                  }
                  onClick={onMarkAllRead}
                >
                  {markAllText}
                </DrawerClose>
              )}
              {changed && onReset && (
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
      onOpenChange={handleOpen}
    >
      <MenuTrigger render={trigger} />
      <MenuContent align="end" aria-label={title} className={styles.content}>
        {showViews && views && (
          <MenuGroup className={styles.viewSection}>
            <MenuGroupLabel className={styles.sectionLabel}>
              {t("ui.patterns.displayMenu.view")}
            </MenuGroupLabel>
            <MenuRadioGroup
              name="display-view"
              value={views.value}
              onValueChange={(value) => {
                views.onChange(value);
              }}
              className={styles.viewControl}
            >
              {views.options.map((option) => (
                <MenuRadioItem
                  key={option.id}
                  value={option.id}
                  closeOnSelect={false}
                  className={styles.viewOption}
                >
                  {optionText(option)}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuGroup>
        )}
        {showViews && (sections.length > 0 || showFacts || changed) && (
          <MenuSeparator />
        )}
        {sections.map((section) => (
          <MenuGroup key={section.id}>
            <MenuItem
              closeOnSelect={false}
              aria-expanded={expanded === section.id}
              className={styles.disclosureItem}
              onSelect={() => {
                setExpanded(expanded === section.id ? undefined : section.id);
              }}
            >
              <span>{section.label}</span>
              <span className={styles.choiceEnd}>
                <span className={styles.choiceValue}>
                  {selectedSummary(section, allLabel, formatList)}
                </span>
                <Icon
                  icon={expanded === section.id ? ChevronUp : ChevronDown}
                  className={styles.chevron}
                />
              </span>
            </MenuItem>
            {expanded === section.id &&
              (section.multiple ? (
                <MenuGroup>
                  {section.options.map((option) => (
                    <MenuCheckboxItem
                      key={option.id}
                      value={option.id}
                      checked={section.values.includes(option.id)}
                      closeOnSelect={false}
                      className={styles.nestedItem}
                      onCheckedChange={(checked) => {
                        section.onValuesChange(
                          toggleValue(section.values, option.id, checked),
                        );
                      }}
                    >
                      {optionText(option)}
                      <MenuItemIndicator />
                    </MenuCheckboxItem>
                  ))}
                </MenuGroup>
              ) : (
                <MenuRadioGroup
                  name={section.id}
                  value={section.value}
                  onValueChange={section.onChange}
                >
                  {section.options.map((option) => (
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
              ))}
          </MenuGroup>
        ))}
        {sections.length > 0 && (showFacts || changed || onMarkAllRead) && (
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
        {onMarkAllRead && (
          <MenuItem disabled={markAllDisabled} onSelect={onMarkAllRead}>
            {markAllText}
          </MenuItem>
        )}
        {showFacts && changed && onReset && <MenuSeparator />}
        {changed && onReset && (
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
