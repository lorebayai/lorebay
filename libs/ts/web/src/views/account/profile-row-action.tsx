"use client";

import { Link } from "@lorebay/ui/link";
import type { ComponentProps } from "react";

export function ProfileRowAction({
  onClick,
  disabled,
  ...props
}: Omit<ComponentProps<typeof Link>, "render" | "href" | "onClick"> & {
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <Link
      {...props}
      render={<button type="button" disabled={disabled} />}
      onClick={() => {
        if (!disabled && props["aria-disabled"] !== true) onClick();
      }}
    />
  );
}
