"use client";

import { useId, useState } from "react";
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

export const widgetGalleryTemplatesLabels: WidgetGalleryTemplatesLabels = {
  inUse: "In use",
  reset: "Reset",
  switch: "Switch",
  cancel: "Cancel",
  confirmTitle: (action, destination, template) =>
    `${action} ${destination} to ${template}?`,
  confirmDescription: (changes) =>
    `Your ${String(changes)} ${changes === 1 ? "change goes" : "changes go"} away.`,
};

export interface WidgetGalleryTemplatesProps {
  heading?: string;
  labels?: Partial<WidgetGalleryTemplatesLabels>;
  templates: readonly WidgetGalleryTemplate[];
  value?: string;
  titleFor: (widgetId: string) => string;
  onSelect: (template: WidgetGalleryTemplate) => void;
  replace?: { destination: string; changes: number };
}

export function WidgetGalleryTemplates(props: WidgetGalleryTemplatesProps) {
  return <TemplateChoices {...props} Heading="h3" />;
}

export function SpaceLayoutTemplates(props: WidgetGalleryTemplatesProps) {
  return <TemplateChoices {...props} Heading="h2" />;
}

function TemplateChoices({
  Heading,
  heading = "Templates",
  labels,
  templates,
  value,
  titleFor,
  onSelect,
  replace,
}: WidgetGalleryTemplatesProps & { Heading: "h2" | "h3" }) {
  const id = useId();
  const [openTemplate, setOpenTemplate] = useState<string>();
  const text = { ...widgetGalleryTemplatesLabels, ...labels };

  return (
    <section className={styles.templates} aria-labelledby={id}>
      <Heading id={id}>{heading}</Heading>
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
              aria-description={sequence.join(", ")}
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
                        {text.confirmTitle(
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
