"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { Checkbox, CheckboxIndicator } from "../../../primitives/checkbox";
import { Field, FieldDescription, FieldLabel } from "../../../primitives/field";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./notification-preferences.module.css";

export interface NotificationCategoryOption {
  key: string;
  name: string;
  description?: string;
  email: boolean;
}

export type NotificationPreferencesProps = Omit<
  PartProps<"fieldset">,
  "children"
> & {
  legend: string;
  categories: readonly NotificationCategoryOption[];
  onEmailChange?: (key: string, email: boolean) => void;
  disabled?: boolean;
  empty?: ReactNode;
};

/** The web app's preferences action reads the category and email field names. */
export function NotificationPreferences({
  legend,
  categories,
  onEmailChange,
  disabled,
  empty,
  render,
  className,
  ...props
}: NotificationPreferencesProps) {
  if (categories.length === 0) return empty;

  const own = {
    className: partClassName(styles.preferences, className),
    disabled,
    children: (
      <>
        <VisuallyHidden render={<legend />}>{legend}</VisuallyHidden>
        {categories.map(({ key, name, description, email }) => (
          <Field key={key} className={styles.category} disabled={disabled}>
            <input type="hidden" name="category" value={key} />
            <Checkbox
              name={`email:${key}`}
              defaultChecked={email}
              onCheckedChange={(checked) =>
                onEmailChange?.(key, checked === true)
              }
            >
              <CheckboxIndicator />
            </Checkbox>
            <FieldLabel>{name}</FieldLabel>
            {description != null && (
              <FieldDescription>{description}</FieldDescription>
            )}
          </Field>
        ))}
      </>
    ),
  };

  return renderElement("fieldset", mergeProps(own, props), render);
}
