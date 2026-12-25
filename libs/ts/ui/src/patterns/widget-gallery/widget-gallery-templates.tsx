"use client";

import { useTranslations } from "#translator";
import { useId, useState } from "react";
import type { Translate } from "../../../messages";
import { useFormats } from "../../format";
import { Button } from "../../primitives/button";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "../../primitives/popover";
import type { WidgetGridTemplate } from "../widget-grid";
import styles from "./widget-gallery.module.css";

export interface WidgetGalleryTemplate extends WidgetGridTemplate {
  description: string;
}

export interface WidgetGalleryTemplatesLabels {
  inUse: string;
  reset: string;
  switch: string;
  cancel: string;
  confirmTitle: (
    action: string,
    destination: string,
    template: string,
  ) => string;
  confirmDescription: (changes: number) => string;
}

export function widgetGalleryTemplatesLabels(
  t: Translate,
): WidgetGalleryTemplatesLabels {
  return {
    inUse: t("ui.patterns.widgetGallery.inUse"),
    reset: t("ui.patterns.widgetGallery.reset"),
    switch: t("ui.patterns.widgetGallery.switch"),
    cancel: t("ui.patterns.widgetGallery.cancel"),
    confirmTitle: (action, destination, template) =>
      t("ui.patterns.widgetGallery.confirmTitleCustom", {
        action,
        destination,
        template,
      }),
    confirmDescription: (changes) =>
      t("ui.patterns.widgetGallery.confirmDescription", {
        changes,
        formatted: String(changes),
      }),
  };
}

export interface WidgetGalleryTemplatesProps {
  heading?: string;
  labels?: Partial<WidgetGalleryTemplatesLabels>;
  templates: readonly WidgetGalleryTemplate[];
  value?: string;
  titleFor: (widgetId: string) => string;
  onSelect: (template: WidgetGalleryTemplate) => void;
  replace?: {
    destination: string;
    changes: number;
    context?: "home" | "overview" | "files";
  };
}

export function WidgetGalleryTemplates(props: WidgetGalleryTemplatesProps) {
  return <TemplateChoices {...props} Heading="h3" />;
}

export function SpaceLayoutTemplates(props: WidgetGalleryTemplatesProps) {
  return <TemplateChoices {...props} Heading="h2" />;
}

function TemplateChoices({
  Heading,
  heading,
  labels,
  templates,
  value,
  titleFor,
  onSelect,
  replace,
}: WidgetGalleryTemplatesProps & { Heading: "h2" | "h3" }) {
  const t = useTranslations();
  const { list, number } = useFormats();
  const id = useId();
  const [openTemplate, setOpenTemplate] = useState<string>();
  const defaults = widgetGalleryTemplatesLabels(t);
  const text: WidgetGalleryTemplatesLabels = {
    ...defaults,
    confirmDescription: (changes) =>
      t("ui.patterns.widgetGallery.confirmDescription", {
        changes,
        formatted: number(changes, { useGrouping: false }),
      }),
    ...labels,
  };

  return (
    <section className={styles.templates} aria-labelledby={id}>
      <Heading id={id}>
        {heading ?? t("ui.patterns.widgetGallery.templates")}
      </Heading>
      <div className={styles.templateList}>
        {templates.map((template) => {
          const current = template.id === value;
          const open = replace != null && openTemplate === template.id;
          const sequence = template.items.map(
            ({ id, size }) => `${titleFor(id)} ${size}`,
          );
          const trigger = (
            <Button
              variant="ghost"
              className={styles.template}
              aria-pressed={current}
              aria-description={list(sequence, "comma")}
              render={(props) => (
                <button
                  {...props}
                  aria-haspopup={replace ? "dialog" : undefined}
                  aria-expanded={replace ? open : undefined}
                />
              )}
              onClick={
                replace
                  ? undefined
                  : () => {
                      onSelect(template);
                    }
              }
            >
              <span className={styles.templateContent}>
                <span className={styles.miniature} aria-hidden="true">
                  {template.items.map(({ id, size }, index) => (
                    <span key={`${id}-${String(index)}`} data-size={size} />
                  ))}
                </span>
                <span className={styles.templateCopy}>
                  <b>{template.name}</b>
                  <span>{template.description}</span>
                </span>
                {current && (
                  <span className={styles.inUse} aria-hidden="true">
                    {text.inUse}
                  </span>
                )}
              </span>
            </Button>
          );

          const action = current ? text.reset : text.switch;
          return (
            <div key={template.id} className={styles.templateSlot}>
              <Popover
                open={open}
                onOpenChange={(nextOpen) => {
                  if (replace)
                    setOpenTemplate(nextOpen ? template.id : undefined);
                }}
              >
                <PopoverTrigger render={trigger} />
                {replace && (
                  <PopoverContent
                    className={styles.confirm}
                    align="start"
                    initialFocus="[data-gallery-cancel]"
                  >
                    <div>
                      <PopoverTitle render={<strong />}>
                        {replace.context && !labels?.confirmTitle
                          ? t("ui.patterns.widgetGallery.confirmTitle", {
                              action: current ? "reset" : "switch",
                              context: replace.context,
                              template: template.name,
                            })
                          : text.confirmTitle(
                              action,
                              replace.destination,
                              template.name,
                            )}
                      </PopoverTitle>{" "}
                      <PopoverDescription render={<span />}>
                        {text.confirmDescription(replace.changes)}
                      </PopoverDescription>
                    </div>
                    <div className={styles.confirmActions}>
                      <PopoverClose
                        render={<Button size="sm" data-gallery-cancel="" />}
                      >
                        {text.cancel}
                      </PopoverClose>
                      <PopoverClose
                        render={
                          <Button
                            size="sm"
                            variant="primary"
                            onClick={() => {
                              setOpenTemplate(undefined);
                              onSelect(template);
                            }}
                          />
                        }
                      >
                        {action}
                      </PopoverClose>
                    </div>
                  </PopoverContent>
                )}
              </Popover>
            </div>
          );
        })}
      </div>
    </section>
  );
}
