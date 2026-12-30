"use client";

import { useTranslations } from "#translator";
import {
  ChevronDown,
  ChevronRight,
  SlidersHorizontal,
  type LucideIcon,
} from "lucide-react";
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
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "../../primitives/popover";
import { RadioGroup, RadioOption } from "../../primitives/radio-group";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "../../primitives/select";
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

export type DisplayFilterOption = {
  value: string;
  label: string;
};

export type DisplayMenuFilter = {
  id: string;
  label: string;
  value?: string;
  options: readonly DisplayFilterOption[];
  onChange: (value: string | undefined) => void;
};

export type DisplayMenuSort = {
  value: string;
  options: readonly DisplayFilterOption[];
  onChange: (value: string) => void;
};

export type DisplayMenuShow = {
  id: string;
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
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
  sort?: DisplayMenuSort;
  filters?: readonly DisplayMenuFilter[];
  shows?: readonly DisplayMenuShow[];
  unreadOnly?: {
    checked: boolean;
    onChange: (checked: boolean) => void;
  };
  onMarkAllRead?: () => void;
  changed?: boolean;
  onReset?: () => void;
  triggerLabel?: string;
  triggerIcon?: LucideIcon;
  /** Shows an icon-only button on compact headers. */
  iconOnly?: boolean;
  className?: string;
};

const allValue = "__all__";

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

export function DisplayMenu(props: DisplayMenuProps) {
  const usesPopoverPanel =
    props.filters !== undefined ||
    props.sort !== undefined ||
    props.shows !== undefined ||
    props.unreadOnly !== undefined ||
    props.onMarkAllRead !== undefined ||
    props.iconOnly !== undefined;
  return usesPopoverPanel ? (
    <PopoverDisplayMenu {...props} />
  ) : (
    <MenuDisplayMenu {...props} />
  );
}

function PopoverDisplayMenu({
  sort,
  filters = [],
  shows = [],
  unreadOnly,
  onMarkAllRead,
  changed = false,
  onReset,
  presentation = "popover",
  className,
  triggerLabel,
  triggerIcon = SlidersHorizontal,
  iconOnly = false,
}: DisplayMenuProps) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  const label = triggerLabel ?? t("ui.patterns.displayMenu.trigger");
  const ariaLabel = changed
    ? t("ui.patterns.displayMenu.triggerChanged")
    : label;

  const trigger = (
    <Button
      type="button"
      variant={iconOnly ? "ghost" : "secondary"}
      size={iconOnly ? "sm" : "md"}
      leadingIcon={triggerIcon}
      className={cx(styles.inboxTrigger, className)}
      aria-label={ariaLabel}
      data-changed={changed || undefined}
      data-icon-only={iconOnly || undefined}
    >
      {!iconOnly && label}
      {changed && <span className={styles.dot} aria-hidden="true" />}
    </Button>
  );

  const controls = (
    <div className={styles.body}>
      {filters.length > 0 && (
        <div className={styles.group}>
          {filters.map((filter) => (
            <div key={filter.id} className={styles.row}>
              <span className={styles.rowLabel}>{filter.label}</span>
              <Select
                value={filter.value ?? allValue}
                onValueChange={(next) => {
                  filter.onChange(
                    !next || next === allValue ? undefined : next,
                  );
                }}
              >
                <SelectTrigger
                  className={styles.selectTrigger}
                  aria-label={filter.label}
                >
                  <SelectValue>
                    {filter.value
                      ? (filter.options.find((o) => o.value === filter.value)
                          ?.label ?? filter.value)
                      : t("ui.patterns.displayMenu.all")}
                  </SelectValue>
                </SelectTrigger>
                <SelectContent>
                  <SelectList>
                    <SelectItem value={allValue}>
                      {t("ui.patterns.displayMenu.all")}
                    </SelectItem>
                    {filter.options.map((option) => (
                      <SelectItem key={option.value} value={option.value}>
                        {option.label}
                      </SelectItem>
                    ))}
                  </SelectList>
                </SelectContent>
              </Select>
            </div>
          ))}
        </div>
      )}
      {sort && sort.options.length > 1 && (
        <div className={styles.group}>
          <div className={styles.row}>
            <span className={styles.rowLabel}>
              {t("ui.patterns.displayMenu.sort")}
            </span>
            <Select
              value={sort.value}
              onValueChange={(next) => {
                if (next) sort.onChange(next);
              }}
            >
              <SelectTrigger
                className={styles.selectTrigger}
                aria-label={t("ui.patterns.displayMenu.sort")}
              >
                <SelectValue>
                  {sort.options.find((o) => o.value === sort.value)?.label ??
                    sort.value}
                </SelectValue>
              </SelectTrigger>
              <SelectContent>
                <SelectList>
                  {sort.options.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                      {option.label}
                    </SelectItem>
                  ))}
                </SelectList>
              </SelectContent>
            </Select>
          </div>
        </div>
      )}
      {(shows.length > 0 || unreadOnly) && (
        <div className={styles.group}>
          <span className={styles.groupTitle}>
            {t("ui.patterns.displayMenu.show")}
          </span>
          <div className={styles.switchList}>
            {shows.map((item) => (
              <SwitchRow
                key={item.id}
                variant={presentation === "sheet" ? "phone" : undefined}
                label={item.label}
                switchProps={{
                  checked: item.checked,
                  onCheckedChange: (checked) => {
                    item.onChange(checked);
                  },
                }}
              />
            ))}
            {unreadOnly && (
              <SwitchRow
                variant={presentation === "sheet" ? "phone" : undefined}
                label={t("ui.patterns.displayMenu.unreadOnly")}
                switchProps={{
                  checked: unreadOnly.checked,
                  onCheckedChange: (checked) => {
                    unreadOnly.onChange(checked);
                  },
                }}
              />
            )}
          </div>
        </div>
      )}
      {(onMarkAllRead || (changed && onReset)) && (
        <div className={styles.footer}>
          {onMarkAllRead && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => {
                onMarkAllRead();
                setOpen(false);
              }}
            >
              {t("ui.patterns.displayMenu.markAllRead")}
            </Button>
          )}
          {changed && onReset && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className={styles.reset}
              onClick={() => {
                onReset();
              }}
            >
              {t("ui.patterns.displayMenu.reset")}
            </Button>
          )}
        </div>
      )}
    </div>
  );

  if (presentation === "sheet") {
    return (
      <PhoneSheet open={open} onOpenChange={setOpen}>
        <PhoneSheetTrigger render={trigger} />
        <PhoneSheetContent title={label}>
          {controls}
          <div className={styles.inboxSheetDone}>
            <Button
              type="button"
              variant="primary"
              size="touch"
              onClick={() => {
                setOpen(false);
              }}
            >
              {t("ui.patterns.displayMenu.done")}
            </Button>
          </div>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  return (
    <Popover open={open} onOpenChange={setOpen} presentation="popover">
      <PopoverTrigger render={trigger} />
      <PopoverContent align="end" aria-label={label} className={styles.popover}>
        {controls}
      </PopoverContent>
    </Popover>
  );
}

function MenuDisplayMenu({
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
  changed = false,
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
