"use client";

import { useTranslations } from "#translator";
import { Check, ChevronDown, Plus, X, type LucideIcon } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";
import type { Translate } from "../../../messages";
import { Icon } from "../../icon";
import { Button, type ButtonProps } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "../../primitives/menu";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import type { WidgetFrameDesktopSize } from "../widget-frame";
import type { WidgetGridGallery as BoardGallery } from "../widget-grid";
import { templateChanges } from "../widget-grid/layout";
import { WidgetGalleryCard } from "./widget-gallery-card";
import {
  SpaceLayoutTemplates,
  widgetGalleryTemplatesLabels,
  WidgetGalleryTemplates,
  type WidgetGalleryTemplatesLabels,
  type WidgetGalleryTemplate,
} from "./widget-gallery-templates";
import styles from "./widget-gallery.module.css";

export interface WidgetGalleryWidget {
  id: string;
  title: string;
  description?: string;
  defaultSize: WidgetFrameDesktopSize;
  /** Render the small preview using the space filter that Add will apply. */
  renderPreview: (scope: readonly string[]) => ReactNode;
}

export interface WidgetGalleryGroup {
  id: string;
  title: string;
  question: string;
  widgets: readonly WidgetGalleryWidget[];
}

export interface WidgetGallerySpace {
  id: string;
  label: string;
}

export interface WidgetGallerySuggestionData {
  id: string;
  title: string;
  icon: LucideIcon;
  detail: ReactNode;
}

export interface WidgetGallerySuggestionLabels {
  suggested: string;
  question: (widget: string) => string;
  add: string;
  dismiss: string;
}

export function widgetGallerySuggestionLabels(
  t: Translate,
): WidgetGallerySuggestionLabels {
  return {
    suggested: t("ui.widgetPatterns.widgetGallery.suggested"),
    question: (widget) =>
      t("ui.widgetPatterns.widgetGallery.question", { widget }),
    add: t("ui.widgetPatterns.widgetGallery.add"),
    dismiss: t("ui.widgetPatterns.widgetGallery.dismiss"),
  };
}

export type WidgetGallerySuggestionProps = {
  title: string;
  onAdd: NonNullable<ButtonProps["onClick"]>;
  onDismiss: NonNullable<ButtonProps["onClick"]>;
  labels?: Partial<WidgetGallerySuggestionLabels>;
} & (
  | { variant?: "card"; icon: LucideIcon; detail: ReactNode; phone?: never }
  | { variant: "line"; icon?: never; detail?: never; phone?: boolean }
);

/** Render at the top of the phone board while the caller's suggestion is eligible. */
export function WidgetGallerySuggestion({
  title,
  variant = "card",
  phone,
  icon,
  detail,
  onAdd,
  onDismiss,
  labels,
}: WidgetGallerySuggestionProps) {
  const t = useTranslations();
  const text = { ...widgetGallerySuggestionLabels(t), ...labels };
  const line = variant === "line";
  const size = line ? (phone ? "touch" : "md") : "sm";
  return (
    <div
      className={styles.suggestion}
      data-variant={variant}
      data-phone={phone || undefined}
      role="group"
      aria-label={text.suggested}
    >
      {icon && (
        <span className={styles.suggestionIcon}>
          <Icon icon={icon} />
        </span>
      )}
      <div className={styles.suggestionCopy}>
        <p>
          {line ? (
            text.question(title)
          ) : (
            <strong>{text.question(title)}</strong>
          )}
          {detail && <> {detail}</>}
        </p>
        <div className={styles.suggestionActions}>
          <Button
            size={size}
            variant={line ? "secondary" : "primary"}
            onClick={onAdd}
          >
            {text.add}
          </Button>
          <Button
            size={size}
            variant="ghost"
            className={styles.dismissSuggestion}
            onClick={onDismiss}
          >
            {text.dismiss}
          </Button>
        </div>
      </div>
    </div>
  );
}

export interface WidgetGalleryLabels
  extends WidgetGallerySuggestionLabels, WidgetGalleryTemplatesLabels {
  /** The board's name in sentences, such as "Home" or "the Overview". */
  destination: string;
  title: string;
  close: string;
  show: string;
  spaces: string;
  allSpaces: string;
  onBoard: string;
  added: string;
  addTo: (widget: string) => string;
  addedName: (widget: string) => string;
}

export function widgetGalleryLabels(
  t: Translate,
  context: "home" | "overview" | "files",
): WidgetGalleryLabels {
  return {
    ...widgetGallerySuggestionLabels(t),
    ...widgetGalleryTemplatesLabels(t),
    destination: t("ui.widgetPatterns.widgetGallery.destination", { context }),
    title: t("ui.widgetPatterns.widgetGallery.title"),
    close: t("ui.widgetPatterns.widgetGallery.close"),
    show: t("ui.widgetPatterns.widgetGallery.show"),
    spaces: t("ui.widgetPatterns.widgetGallery.spaces"),
    allSpaces: t("ui.widgetPatterns.widgetGallery.allSpaces"),
    onBoard: t("ui.widgetPatterns.widgetGallery.onBoard", { context }),
    added: t("ui.widgetPatterns.widgetGallery.added"),
    addTo: (widget) =>
      t("ui.widgetPatterns.widgetGallery.addTo", { context, widget }),
    addedName: (widget) =>
      t("ui.widgetPatterns.widgetGallery.addedName", { widget }),
  };
}

export interface WidgetGalleryProps {
  labels?: Partial<WidgetGalleryLabels>;
  board: BoardGallery;
  context: "home" | "overview" | "files";
  /** The widget or template chooser inside the space layout editor’s dialog. */
  presentation?: "widget-picker" | "template-picker";
  groups: readonly WidgetGalleryGroup[];
  templates: readonly WidgetGalleryTemplate[];
  spaces?: readonly WidgetGallerySpace[];
  suggestion?: WidgetGallerySuggestionData & { onDismiss: () => void };
  /** Why no more widgets can be added; shown above the widget picker's categories. */
  full?: string;
}

const everySpace: readonly string[] = [];

export function WidgetGallery({
  board,
  context,
  groups,
  templates,
  spaces = [],
  suggestion,
  labels,
  presentation,
  full,
}: WidgetGalleryProps) {
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const [filterId, setFilterId] = useState("");
  const [announcement, setAnnouncement] = useState("");
  const [pickedCategory, pickCategory] = useState("");
  const t = useTranslations();
  const home = context === "home";
  const text = { ...widgetGalleryLabels(t, context), ...labels };
  const allSpaces: WidgetGallerySpace = { id: "", label: text.allSpaces };
  const { items, templateId } = board.value;
  const onBoard = new Set(items.map((item) => item.id));
  const added = new Set(
    items
      .filter((item) => board.addedKeys?.includes(item.key))
      .map((item) => item.id),
  );
  const active = templates.find((template) => template.id === templateId);
  const changes = active ? templateChanges(items, active) : 0;
  const widgets = groups.flatMap((group) => group.widgets);
  const titles = new Map(widgets.map((widget) => [widget.id, widget.title]));
  const filter =
    (home && spaces.find((space) => space.id === filterId)) || allSpaces;
  const scope = filter.id ? [filter.id] : everySpace;
  const suggestionWidget = widgets.find(
    (widget) => widget.id === suggestion?.id,
  );
  const showSuggestion =
    home && suggestion && suggestionWidget && !onBoard.has(suggestion.id);

  function add(widget: WidgetGalleryWidget) {
    if (full) return undefined;
    return board.add({ id: widget.id, size: widget.defaultSize, scope });
  }

  function chooseTemplate(template: WidgetGalleryTemplate) {
    if (template.id === templateId && !changes) {
      setAnnouncement(
        t("ui.widgetPatterns.widgetGallery.alreadyUses", {
          context,
          template: `\u2068${template.name}\u2069`,
        }),
      );
      return;
    }
    board.applyTemplate(template.id);
  }

  function filterBy(spaceId: string) {
    setFilterId(spaceId);
    const space = spaces.find((option) => option.id === spaceId);
    setAnnouncement(
      space
        ? t("ui.widgetPatterns.widgetGallery.showingSpaceOnly", {
            space: `\u2068${space.label}\u2069`,
          })
        : t("ui.widgetPatterns.widgetGallery.showingEverySpace"),
    );
  }

  if (presentation === "template-picker") {
    return (
      <SpaceLayoutTemplates
        templates={templates}
        labels={text}
        value={templateId}
        titleFor={(widgetId) => titles.get(widgetId) ?? widgetId}
        onSelect={(template) => {
          chooseTemplate(template);
          board.close();
        }}
        replace={changes ? { context, changes } : undefined}
      />
    );
  }
  if (presentation === "widget-picker") {
    const categories = groups
      .map((group) => ({
        ...group,
        widgets: group.widgets.filter((widget) => !onBoard.has(widget.id)),
      }))
      .filter(({ widgets }) => widgets.length > 0);
    const category =
      categories.find(({ id }) => id === pickedCategory) ?? categories[0];
    if (!category)
      return <p>{t("ui.widgetPatterns.widgetGallery.allInLayout")}</p>;
    return (
      <>
        {full && (
          <p className={styles.full} role="status">
            {full}
          </p>
        )}
        <div className={styles.catalog}>
          <div
            className={styles.categories}
            role="group"
            aria-label={t("ui.widgetPatterns.widgetGallery.widgetGroups")}
          >
            {categories.map((option) => (
              <Button
                key={option.id}
                variant="ghost"
                aria-pressed={option.id === category.id}
                onClick={() => {
                  pickCategory(option.id);
                }}
              >
                {option.title}
              </Button>
            ))}
          </div>
          <section className={styles.choices} aria-labelledby={id}>
            <h3 id={id}>{category.question}</h3>
            {category.widgets.map((widget) => (
              <WidgetGalleryCard
                key={widget.id}
                title={widget.title}
                description={widget.description}
                preview={widget.renderPreview(everySpace)}
                heading={context !== "overview"}
                disabled={Boolean(full)}
                addAriaLabel={text.addTo(widget.title)}
                addedAriaLabel={text.addedName(widget.title)}
                onAdd={() => {
                  if (add(widget)) board.close();
                }}
              />
            ))}
          </section>
        </div>
      </>
    );
  }

  return (
    <div className={styles.root}>
      <div className={styles.header}>
        <h2 ref={heading} tabIndex={-1}>
          {text.title}
        </h2>
        <IconButton
          label={text.close}
          icon={X}
          size="sm"
          onClick={board.close}
        />
      </div>
      {showSuggestion && (
        <WidgetGallerySuggestion
          title={suggestion.title}
          icon={suggestion.icon}
          detail={suggestion.detail}
          labels={text}
          onAdd={(event) => {
            if (add(suggestionWidget) && event.detail === 0)
              heading.current?.focus();
          }}
          onDismiss={(event) => {
            if (event.detail === 0) heading.current?.focus();
            suggestion.onDismiss();
            setAnnouncement(
              t("ui.widgetPatterns.widgetGallery.suggestionDismissed", {
                widget: suggestion.title,
              }),
            );
          }}
        />
      )}
      {templates.length > 0 && (
        <WidgetGalleryTemplates
          templates={templates}
          labels={text}
          value={templateId}
          titleFor={(widgetId) => titles.get(widgetId) ?? widgetId}
          onSelect={chooseTemplate}
          replace={changes ? { context, changes } : undefined}
        />
      )}
      {home && spaces.length > 0 && (
        <div className={styles.filter}>
          <span>{text.show}</span>
          <Menu>
            <MenuTrigger className={styles.filterTrigger}>
              {filter.label}
              <Icon icon={ChevronDown} className={styles.smallIcon} />
            </MenuTrigger>
            <MenuContent aria-label={text.spaces} sideOffset={4}>
              <MenuRadioGroup value={filter.id} onValueChange={filterBy}>
                {[allSpaces, ...spaces].map((space) => (
                  <MenuRadioItem key={space.id} value={space.id} closeOnSelect>
                    <MenuItemIndicator />
                    {space.label}
                  </MenuRadioItem>
                ))}
              </MenuRadioGroup>
            </MenuContent>
          </Menu>
        </div>
      )}
      {groups.map((group, index) => {
        const labelId = `${id}-group-${String(index)}`;
        return (
          <section
            key={group.id}
            className={styles.group}
            aria-labelledby={labelId}
          >
            <div className={styles.groupHeading}>
              <h3 id={labelId}>{group.title}</h3>
              <p dir="auto">{group.question}</p>
            </div>
            {group.widgets.map((widget) => {
              const recentlyAdded = added.has(widget.id);
              return (
                <article
                  className={styles.card}
                  aria-label={widget.title}
                  key={widget.id}
                >
                  <div className={styles.preview} aria-hidden="true" inert>
                    <div className={styles.previewScale}>
                      {widget.renderPreview(scope)}
                    </div>
                  </div>
                  <div className={styles.cardFooter}>
                    <b>{widget.title}</b>
                    {onBoard.has(widget.id) && !recentlyAdded ? (
                      <span className={styles.onBoard}>
                        <Icon icon={Check} className={styles.smallIcon} />
                        {text.onBoard}
                      </span>
                    ) : (
                      <Button
                        className={styles.add}
                        size="sm"
                        leadingIcon={recentlyAdded ? Check : Plus}
                        aria-label={
                          recentlyAdded
                            ? text.addedName(widget.title)
                            : text.addTo(widget.title)
                        }
                        disabled={recentlyAdded}
                        focusableWhenDisabled
                        onClick={() => {
                          add(widget);
                        }}
                      >
                        {recentlyAdded ? text.added : text.add}
                      </Button>
                    )}
                  </div>
                </article>
              );
            })}
          </section>
        );
      })}
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </div>
  );
}
