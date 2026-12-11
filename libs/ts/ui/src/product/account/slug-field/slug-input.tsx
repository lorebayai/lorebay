"use client";

import { useId } from "react";
import { Input, type InputProps } from "../../../primitives/input";
import { cx } from "../../../styles/cx";
import styles from "./slug-input.module.css";

export type SlugInputProps = Omit<InputProps, "size" | "prefix"> & {
  /** The server address before the name, including its trailing slash. */
  prefix: string;
};

/** An address's editable name after its fixed prefix, for a form that checks it on submit. */
export function SlugInput({ prefix, className, ...props }: SlugInputProps) {
  const prefixId = useId();
  return (
    <div className={styles.address} dir="ltr">
      <span id={prefixId} className={styles.prefix}>
        {prefix}
      </span>
      <Input
        autoCapitalize="none"
        spellCheck={false}
        aria-describedby={prefixId}
        {...props}
        className={cx(styles.input, className)}
      />
    </div>
  );
}
