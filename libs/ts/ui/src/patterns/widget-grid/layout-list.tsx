"use client";

import { useTranslations } from "#translator";
import {
  Check,
  ChevronLeft,
  ChevronRight,
  LayoutGrid,
  RotateCcw,
  X,
} from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../primitives/menu";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "../../primitives/popover";
import {
  scrollFadeClass,
  useBlockScrollFade,
} from "../../primitives/scroll-area";
import { Switch, SwitchThumb } from "../../primitives/switch";
import { observeBlockScrollEdges } from "../../styles/scroll-edges";
import { PhoneSheet, PhoneSheetContent } from "../phone-sheet";
import { SortableList, type SortableListEntry } from "../sortable-list";
import css from "./layout-list.module.css";

export interface LayoutListSpace {
  id: string;
  name: string;
}

export interface LayoutListEntry {
  id: string;
  kind: string;
  label: string;
  on: boolean;
  /** True when the card cannot be switched off (e.g. Waiting on you while something waits). */
  lockedOn?: boolean;
  options?: ReactNode;
  /** Shown after the name when space scoping is available. */
  scopeLabel?: string;
  /** When provided, an arrow lets the reader limit this card to one space or all spaces. */
  spaces?: readonly LayoutListSpace[];
  selectedSpaceIds?: readonly string[];
  onScopeChange?: (id: string, spaceIds: readonly string[]) => void;
}

export interface LayoutListSet {
  id: string;
  name: string;
  description?: string;
  changes: number;
  active?: boolean;
}

export interface LayoutListProps {
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  phone?: boolean;
  title?: string;
  disabled?: boolean;
  saving?: boolean;
  saveDisabled?: boolean;
  error?: ReactNode;
  entries: readonly LayoutListEntry[];
  onToggle: (id: string, on: boolean, index?: number) => void;
  onReorder: (onIds: readonly string[]) => void;
  beforeSets?: ReactNode;
  sets?: readonly LayoutListSet[];
  onApplySet?: (id: string) => void;
  onReset?: () => void;
  onVersions?: () => void;
  mode: "instant" | "manual";
  onCancel?: () => void;
  onSave?: () => void;
  /** Notice shown directly above the manual Cancel/Save footer (e.g. shared space scope). */
  footerNotice?: ReactNode;
  /** Shown when adding is disabled by the card limit. */
  limitReached?: string;
  /** Custom trigger element; defaults to the grid-icon "Edit layout" button. */
  trigger?: ReactNode;
  triggerRef?: React.RefObject<HTMLButtonElement | null>;
}

function ScopePicker({
  entry,
  disabled,
  phone,
}: {
  entry: LayoutListEntry;
  disabled?: boolean;
  phone?: boolean;
}) {
  const t = useTranslations();
  const spaces = entry.spaces;
  if (!spaces?.length || !entry.onScopeChange) return null;
  const selected = new Set(entry.selectedSpaceIds ?? []);
  const allLabel = t("ui.widgetPatterns.widgetGrid.allSpaces");
  const currentLabel =
    selected.size === 0
      ? undefined
      : selected.size === 1
        ? (spaces.find((s) => selected.has(s.id))?.name ??
          entry.scopeLabel ??
          allLabel)
        : (entry.scopeLabel ??
          t("ui.widgetPatterns.widgetGrid.spacesCount", {
            count: selected.size,
          }));
  return (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        render={
          currentLabel ? (
            <Button
              variant="ghost"
              size="sm"
              className={css.scopeButton}
              trailingIcon={ChevronRight}
              disabled={disabled}
              aria-label={t("ui.widgetPatterns.widgetGrid.spacesForSelected", {
                scope: currentLabel,
                widget: entry.label,
              })}
            >
              {currentLabel}
            </Button>
          ) : (
            <IconButton
              size="sm"
              icon={ChevronRight}
              disabled={disabled}
              label={t("ui.widgetPatterns.widgetGrid.spacesFor", {
                widget: entry.label,
              })}
            />
          )
        }
      />
      <MenuContent align="end" className={css.spaceMenu}>
        <MenuItem
          onSelect={() => {
            entry.onScopeChange?.(entry.id, []);
          }}
        >
          <span>{allLabel}</span>
          {selected.size === 0 && (
            <Icon icon={Check} className={css.spaceCheck} />
          )}
        </MenuItem>
        {spaces.map((space) => {
          const isSelected = selected.size === 1 && selected.has(space.id);
          return (
            <MenuItem
              key={space.id}
              onSelect={() => {
                entry.onScopeChange?.(entry.id, [space.id]);
              }}
            >
              <span>{space.name}</span>
              {isSelected && <Icon icon={Check} className={css.spaceCheck} />}
            </MenuItem>
          );
        })}
      </MenuContent>
    </Menu>
  );
}

export function LayoutList({
  open: controlledOpen,
  onOpenChange: controlledOnOpenChange,
  phone = false,
  title,
  disabled = false,
  saving = false,
  saveDisabled = false,
  error,
  entries,
  onToggle,
  onReorder,
  beforeSets,
  sets,
  onApplySet,
  onReset,
  onVersions,
  mode,
  onCancel,
  onSave,
  footerNotice,
  limitReached,
  trigger,
  triggerRef,
}: LayoutListProps) {
  const t = useTranslations();
  const [internalOpen, setInternalOpen] = useState(false);
  const [view, setView] = useState<"list" | "sets">("list");
  const [previewSetId, setPreviewSetId] = useState<string | null>(null);
  const [previewingReset, setPreviewingReset] = useState(false);
  const [parked, setParked] = useState<
    readonly { entry: LayoutListEntry; index: number }[]
  >([]);
  const [showAllOff, setShowAllOff] = useState(false);
  const localTriggerRef = useRef<HTMLButtonElement | null>(null);
  const buttonRef = triggerRef ?? localTriggerRef;
  const sheetScroll = useBlockScrollFade();

  const isControlled = controlledOpen !== undefined;
  const open = isControlled ? controlledOpen : internalOpen;
  const setOpen = (next: boolean) => {
    if (!next) {
      setView("list");
      setPreviewSetId(null);
      setPreviewingReset(false);
      setShowAllOff(false);
      setParked([]);
    }
    if (isControlled) controlledOnOpenChange?.(next);
    else setInternalOpen(next);
  };

  const heading = title ?? t("ui.widgetPatterns.widgetGrid.edit");
  const controlsDisabled = disabled || saving;
  const onEntries = entries.filter((e) => e.on);
  const parkedRows = parked.filter(
    ({ entry }) =>
      !onEntries.some(
        ({ id, kind, lockedOn }) =>
          id === entry.id || (lockedOn && kind === entry.kind),
      ),
  );
  const rows = [...onEntries];
  for (const { entry, index } of parkedRows)
    rows.splice(index, 0, { ...entry, on: false });
  const offEntries = entries.filter(
    (e) => !e.on && !parkedRows.some(({ entry }) => entry.kind === e.kind),
  );
  const visibleOffEntries =
    phone && !showAllOff && offEntries.length > 2
      ? offEntries.slice(0, 2)
      : offEntries;
  const hiddenOffCount = offEntries.length - visibleOffEntries.length;
  const hasSets = Boolean(sets?.length || onReset || onVersions);
  const previewSet = sets?.find((s) => s.id === previewSetId);
  const confirming = Boolean(previewSet || previewingReset);

  const sortableEntries: SortableListEntry[] = rows.map((entry, index) => ({
    id: entry.id,
    zone: "on",
    label: entry.label,
    sortable: entry.on && !entry.lockedOn,
    trailing: (
      <span className={css.rowActions}>
        {!entry.options && (
          <ScopePicker
            entry={entry}
            disabled={controlsDisabled || !entry.on}
            phone={phone}
          />
        )}
        {entry.options && <span inert={!entry.on}>{entry.options}</span>}
        <Switch
          checked={entry.on}
          disabled={
            controlsDisabled ||
            entry.lockedOn ||
            (!entry.on && Boolean(limitReached))
          }
          aria-label={entry.label}
          onCheckedChange={(checked) => {
            if (entry.lockedOn) return;
            if (!checked) {
              setParked((current) =>
                [...current, { entry, index }].sort(
                  (a, b) => a.index - b.index,
                ),
              );
            } else {
              setParked((current) =>
                current.filter((row) => row.entry.id !== entry.id),
              );
            }
            onToggle(
              entry.id,
              checked,
              rows.slice(0, index).filter((row) => row.on).length,
            );
          }}
        >
          <SwitchThumb />
        </Switch>
      </span>
    ),
  }));

  const body =
    view === "sets" && hasSets ? (
      <div className={css.section}>
        {previewingReset ? (
          <div className={css.setCard}>
            <div className={css.setHead}>
              <strong className={css.setName}>
                {t("ui.widgetPatterns.widgetGrid.resetToTemplate")}
              </strong>
            </div>
            <p className={css.setMeta}>
              {t("ui.widgetPatterns.widgetGrid.resetConfirm")}
            </p>
            <div className={css.setActions}>
              <Button
                variant="ghost"
                size={phone ? "touch" : "sm"}
                disabled={controlsDisabled}
                onClick={() => {
                  setPreviewingReset(false);
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.cancel")}
              </Button>
              <Button
                variant="primary"
                size={phone ? "touch" : "sm"}
                disabled={controlsDisabled}
                onClick={() => {
                  setParked([]);
                  onReset?.();
                  setPreviewingReset(false);
                  setView("list");
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.reset")}
              </Button>
            </div>
          </div>
        ) : previewSet ? (
          <div className={css.setCard}>
            <div className={css.setHead}>
              <strong className={css.setName}>{previewSet.name}</strong>
            </div>
            {previewSet.description && (
              <p className={css.setMeta}>{previewSet.description}</p>
            )}
            <p className={css.setMeta}>
              {t("ui.widgetPatterns.widgetGrid.setChanges", {
                count: previewSet.changes,
              })}
            </p>
            <div className={css.setActions}>
              <Button
                variant="ghost"
                size={phone ? "touch" : "sm"}
                disabled={controlsDisabled}
                onClick={() => {
                  setPreviewSetId(null);
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.cancel")}
              </Button>
              <Button
                variant="primary"
                size={phone ? "touch" : "sm"}
                disabled={controlsDisabled}
                onClick={() => {
                  setParked([]);
                  onApplySet?.(previewSet.id);
                  setPreviewSetId(null);
                  setView("list");
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.applySet")}
              </Button>
            </div>
          </div>
        ) : (
          <>
            {sets?.map((set) => (
              <div key={set.id} className={css.setCard}>
                <div className={css.setHead}>
                  <strong className={css.setName}>{set.name}</strong>
                  {set.active ? (
                    <span className={css.setMeta}>
                      {t("ui.widgetPatterns.widgetGrid.inUse")}
                    </span>
                  ) : (
                    onApplySet && (
                      <Button
                        variant="ghost"
                        size="sm"
                        disabled={controlsDisabled}
                        onClick={() => {
                          if (set.changes > 0) setPreviewSetId(set.id);
                          else {
                            setParked([]);
                            onApplySet(set.id);
                            setView("list");
                          }
                        }}
                      >
                        {t("ui.widgetPatterns.widgetGrid.useSet")}
                      </Button>
                    )
                  )}
                </div>
                {set.description && (
                  <p className={css.setMeta}>{set.description}</p>
                )}
              </div>
            ))}
            {onReset && (
              <Button
                variant="ghost"
                size="sm"
                leadingIcon={RotateCcw}
                disabled={controlsDisabled}
                onClick={() => {
                  setPreviewingReset(true);
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.resetToTemplate")}
              </Button>
            )}
            {onVersions && (
              <Button
                variant="ghost"
                size="sm"
                trailingIcon={ChevronRight}
                disabled={controlsDisabled}
                onClick={() => {
                  setOpen(false);
                  onVersions();
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.versions")}
              </Button>
            )}
          </>
        )}
      </div>
    ) : (
      <>
        {rows.length > 0 && (
          <div className={css.section}>
            <SortableList
              label={heading}
              zones={[{ id: "on", label: heading, emptyLabel: "" }]}
              items={sortableEntries}
              disabled={controlsDisabled}
              hideZoneHeading
              onReorder={(next) => {
                onReorder(
                  next
                    .filter((item) => rows.find(({ id }) => id === item.id)?.on)
                    .map((item) => item.id),
                );
              }}
            />
          </div>
        )}
        {offEntries.length > 0 && (
          <div className={css.section}>
            {visibleOffEntries.map((entry) => (
              <div key={entry.id} className={css.row}>
                <span className={css.rowLabel}>{entry.label}</span>
                <span className={css.rowActions}>
                  <Switch
                    checked={false}
                    disabled={controlsDisabled || Boolean(limitReached)}
                    aria-label={entry.label}
                    onCheckedChange={(checked) => {
                      if (checked && !limitReached) onToggle(entry.id, true);
                    }}
                  >
                    <SwitchThumb />
                  </Switch>
                </span>
              </div>
            ))}
            {hiddenOffCount > 0 && (
              <Button
                variant="ghost"
                size="sm"
                className={css.disclosure}
                onClick={() => {
                  setShowAllOff(true);
                }}
              >
                <span className={css.disclosureContent}>
                  {t("ui.widgetPatterns.widgetGrid.moreCards", {
                    count: hiddenOffCount,
                  })}
                  <Icon icon={ChevronRight} size="sm" />
                </span>
              </Button>
            )}
            {limitReached && <p className={css.setMeta}>{limitReached}</p>}
          </div>
        )}
        {beforeSets && <div className={css.section}>{beforeSets}</div>}
      </>
    );

  const setsLink = view === "list" && hasSets && (
    <div className={css.setsFooter}>
      <Button
        variant="ghost"
        size="sm"
        className={css.disclosure}
        disabled={controlsDisabled}
        onClick={() => {
          setView("sets");
        }}
      >
        <span className={css.disclosureContent}>
          {t("ui.widgetPatterns.widgetGrid.readyMadeSets")}
          <Icon icon={ChevronRight} size="sm" />
        </span>
      </Button>
    </div>
  );

  const footer = confirming ? null : mode === "manual" ? (
    <>
      {footerNotice && <p className={css.footerNotice}>{footerNotice}</p>}
      <div className={css.footer}>
        <Button
          variant="ghost"
          size={phone ? "touch" : "sm"}
          disabled={saving}
          onClick={() => {
            onCancel?.();
            setOpen(false);
          }}
        >
          {t("ui.widgetPatterns.widgetGrid.cancel")}
        </Button>
        <Button
          variant="primary"
          size={phone ? "touch" : "sm"}
          loading={saving}
          disabled={disabled || saveDisabled}
          onClick={() => {
            onSave?.();
          }}
        >
          {t("ui.widgetPatterns.widgetGrid.save")}
        </Button>
      </div>
    </>
  ) : null;

  if (phone) {
    return (
      <PhoneSheet
        open={open}
        onOpenChange={(next) => {
          if (!next && mode === "manual" && !saving) onCancel?.();
          setOpen(next);
        }}
      >
        <PhoneSheetContent
          title={
            view === "sets"
              ? t("ui.widgetPatterns.widgetGrid.readyMadeSets")
              : heading
          }
          titleAction={
            mode === "instant" && view === "list" ? (
              <Button
                variant="ghost"
                size="sm"
                className={css.sheetTitleDone}
                onClick={() => {
                  setOpen(false);
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.done")}
              </Button>
            ) : undefined
          }
          finalFocus={() => buttonRef.current}
        >
          <div className={css.sheetBody}>
            {view === "sets" && (
              <div className={css.sheetTopActions}>
                <Button
                  variant="ghost"
                  size="sm"
                  leadingIcon={ChevronLeft}
                  onClick={() => {
                    setView("list");
                    setPreviewSetId(null);
                    setPreviewingReset(false);
                  }}
                >
                  {heading}
                </Button>
              </div>
            )}
            {error && <div className={css.error}>{error}</div>}
            <div
              className={[css.sheetScroll, scrollFadeClass].join(" ")}
              ref={sheetScroll}
            >
              {body}
            </div>
            {setsLink}
            {footer}
          </div>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  const defaultTrigger = (
    <Button
      ref={buttonRef}
      variant="secondary"
      size="page-action"
      leadingIcon={LayoutGrid}
      aria-label={heading}
    >
      {heading}
    </Button>
  );

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        if (!next && mode === "manual" && !saving) onCancel?.();
        setOpen(next);
      }}
    >
      {(!isControlled || trigger !== undefined) && (
        <PopoverTrigger
          render={trigger ? (trigger as React.ReactElement) : defaultTrigger}
        />
      )}
      <PopoverContent
        align="end"
        className={css.popover}
        finalFocus={() => buttonRef.current}
      >
        <div className={css.head}>
          <PopoverTitle className={css.headTitle}>
            {view === "sets" && (
              <IconButton
                size="sm"
                icon={ChevronLeft}
                label={heading}
                onClick={() => {
                  setView("list");
                  setPreviewSetId(null);
                  setPreviewingReset(false);
                }}
              />
            )}
            <span>
              {view === "sets"
                ? t("ui.widgetPatterns.widgetGrid.readyMadeSets")
                : heading}
            </span>
          </PopoverTitle>
          <PopoverClose
            disabled={saving}
            render={
              <IconButton
                size="sm"
                icon={X}
                disabled={saving}
                label={t("ui.widgetPatterns.widgetGrid.done")}
              />
            }
          />
        </div>
        {error && <div className={css.error}>{error}</div>}
        <div
          className={css.scroll}
          ref={(node) => (node ? observeBlockScrollEdges(node) : undefined)}
        >
          {body}
        </div>
        {setsLink}
        {footer}
      </PopoverContent>
    </Popover>
  );
}
