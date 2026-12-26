"use client";

import { useTranslations } from "#translator";
import { CircleCheck, CircleHelp, Plug, Terminal } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { VendorMark } from "../../../brand/vendor-mark";
import type { ToolMark } from "../../../brand/vendor-mark/tool-marks";
import { findTool } from "../../../brand/vendor-mark/vendors";
import { Icon } from "../../../icon";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { cx } from "../../../styles/cx";
import styles from "./harness-logo.module.css";

export function resolveHarness(harness?: string) {
  const name = harness?.trim() || "Custom client";
  const match = findTool(name);
  return { name: match?.name ?? name, mark: match?.mark };
}

export type HarnessProvenance = "verified" | "declared" | "unknown" | "missing";

const provenanceDetails = {
  verified: "ui.agents.harnessLogo.verifiedDetail",
  declared: "ui.agents.harnessLogo.declaredDetail",
  unknown: "ui.agents.harnessLogo.unknownDetail",
} as const satisfies Record<Exclude<HarnessProvenance, "missing">, string>;

const provenanceLabels = {
  verified: "ui.agents.harnessLogo.verifiedTool",
  declared: "ui.agents.harnessLogo.declaredTool",
  unknown: "ui.agents.harnessLogo.unknownTool",
} as const satisfies Record<Exclude<HarnessProvenance, "missing">, string>;

export function harnessNamedBy(
  visibleName: string | null | undefined,
  harness?: string,
): boolean {
  if (!visibleName) return false;
  const shown = visibleName.trim().toLowerCase();
  if (!shown) return false;
  const toolName = resolveHarness(harness).name;
  if (shown === toolName.trim().toLowerCase()) return true;
  const matchedShown = findTool(shown);
  const matchedTool = findTool(toolName);
  return matchedShown !== undefined && matchedShown.id === matchedTool?.id;
}

type HarnessLogoBaseProps = {
  /** A known harness identifier or a custom client's display name. */
  harness?: string;
  /** How Lorebay knows the harness. Missing omits the logo. */
  provenance?: HarnessProvenance;
  variant?: "monochrome" | "brand";
  size?: "row" | "header";
  className?: string;
};

export type HarnessLogoProps = HarnessLogoBaseProps &
  (
    | {
        /** Use nested when the logo sits inside a link or other interactive control. */
        presentation?: "icon" | "nested";
        /** Visible name beside the logo so a matching tool name isn't read twice; null when none is beside it. */
        namedBy: string | null;
      }
    | {
        presentation: "named";
        namedBy?: string | null;
      }
  );

export function HarnessLogo({
  harness,
  provenance,
  namedBy,
  variant = "monochrome",
  size = "row",
  presentation = "icon",
  className,
}: HarnessLogoProps) {
  const t = useTranslations();
  if (provenance === "missing") {
    return presentation === "named" ? (
      <span className={cx(styles.strength, className)}>
        {t("ui.agents.harnessLogo.noToolGiven")}
      </span>
    ) : null;
  }
  if (provenance === "unknown" && presentation === "named") {
    return (
      <span className={cx(styles.strength, className)}>
        {t("ui.agents.harnessLogo.toolUnknown")}
      </span>
    );
  }

  const { name: resolvedName, mark } = resolveHarness(
    provenance === "unknown" ? "Unknown tool" : harness,
  );
  const name =
    provenance === "unknown"
      ? t(provenanceLabels.unknown)
      : harness?.trim()
        ? resolvedName
        : t("ui.agents.harnessLogo.customClient");
  const detail =
    provenance && t(provenanceDetails[provenance], { brand: t("brand") });
  const markProps = {
    "data-mark": mark,
    "data-size": size,
    "data-variant": variant,
  };
  const glyph = mark ? (
    <VendorMark vendor={name} kind="tool" className={styles.glyph} />
  ) : (
    <Icon
      icon={/terminal|cli/i.test(name) ? Terminal : Plug}
      className={styles.glyph}
    />
  );

  if (presentation === "named") {
    const identity = (
      <span className={cx(styles.named, !provenance && className)}>
        <span {...markProps} className={styles.mark}>
          {glyph}
        </span>
        <span className={styles.name}>{name}</span>
      </span>
    );
    if (!provenance) return identity;
    return (
      <span className={cx(styles.strength, className)}>
        {provenance === "verified" ? (
          <>
            {identity}
            <span aria-hidden="true">·</span>
            <span className={styles.strengthCue}>
              <Icon icon={CircleCheck} className={styles.verifiedIcon} />
              {t("ui.agents.harnessLogo.verified")}
            </span>
          </>
        ) : (
          <>
            <span className={styles.strengthCue}>
              <Icon icon={CircleHelp} />
              {t("ui.agents.harnessLogo.declared")}
            </span>
            {identity}
          </>
        )}
      </span>
    );
  }

  const sameName = harnessNamedBy(
    namedBy,
    provenance === "unknown" ? "Unknown tool" : harness,
  );
  const label = sameName && provenance ? t(provenanceLabels[provenance]) : name;
  const nested = presentation === "nested";

  return (
    <HarnessTooltip
      name={name}
      label={label}
      detail={detail}
      decorative={sameName && (!detail || nested)}
      nested={nested}
      markProps={markProps}
      className={className}
    >
      {glyph}
    </HarnessTooltip>
  );
}

interface HarnessTooltipProps {
  name: string;
  label: string;
  detail?: string;
  decorative: boolean;
  nested: boolean;
  markProps: {
    "data-mark": ToolMark | undefined;
    "data-size": NonNullable<HarnessLogoProps["size"]>;
    "data-variant": NonNullable<HarnessLogoProps["variant"]>;
  };
  className?: string;
  children: ReactNode;
}

function HarnessTooltip({
  name,
  label,
  detail,
  decorative,
  nested,
  markProps,
  className,
  children,
}: HarnessTooltipProps) {
  const [open, setOpen] = useState(false);
  const [hovered, setHovered] = useState(false);
  const hoverDismissed = useRef(false);
  const nonInteractive = nested || decorative;

  useEffect(() => {
    if (!open && !hovered) return;
    const dismissOnScroll = () => {
      hoverDismissed.current = true;
      setOpen(false);
    };
    // ui-sdk handles Escape after opening; remember it during the hover delay too.
    const dismissPendingOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") hoverDismissed.current = true;
    };
    window.addEventListener("scroll", dismissOnScroll, {
      capture: true,
      passive: true,
    });
    if (hovered)
      window.addEventListener("keydown", dismissPendingOnEscape, true);
    return () => {
      window.removeEventListener("scroll", dismissOnScroll, true);
      window.removeEventListener("keydown", dismissPendingOnEscape, true);
    };
  }, [open, hovered]);

  return (
    <Tooltip
      toggleable={!nonInteractive}
      type={detail ? "description" : "label"}
      open={open}
      onOpenChange={(next, details) => {
        if (
          next &&
          details.reason === "trigger-hover" &&
          hoverDismissed.current
        ) {
          details.cancel();
          return;
        }
        setOpen(next);
      }}
    >
      <TooltipTrigger
        {...markProps}
        className={cx(
          styles.mark,
          nonInteractive ? undefined : styles.trigger,
          className,
        )}
        aria-label={decorative ? undefined : label}
        onPointerEnter={(event) => {
          if (event.pointerType !== "mouse") return;
          hoverDismissed.current = false;
          setHovered(true);
        }}
        onPointerLeave={(event) => {
          if (event.pointerType === "mouse") setHovered(false);
        }}
        render={
          nonInteractive
            ? (props) => (
                <span
                  {...props}
                  role={decorative ? undefined : "img"}
                  tabIndex={undefined}
                  aria-hidden={decorative || undefined}
                  aria-label={decorative ? undefined : label}
                />
              )
            : undefined
        }
      >
        {children}
      </TooltipTrigger>
      <TooltipContent align="center" sideOffset={10}>
        {detail ? (
          <>
            <span aria-hidden="true">{name}</span>
            <span className={styles.detail}>{detail}</span>
          </>
        ) : (
          name
        )}
      </TooltipContent>
    </Tooltip>
  );
}
