import type { ReactNode } from "react";
import { useColorMode, useThemeConfig } from "@docusaurus/theme-common";
import useIsBrowser from "@docusaurus/useIsBrowser";
import { translate } from "@docusaurus/Translate";
import { Icon } from "@lorebay/ui/icon";
import { Moon, Sun } from "lucide-react";

export interface Props {
  className?: string;
}

export default function NavbarColorModeToggle({ className }: Props): ReactNode {
  const { disableSwitch } = useThemeConfig().colorMode;
  const { colorMode, setColorMode } = useColorMode();
  const isBrowser = useIsBrowser();

  if (disableSwitch) return null;

  const isDark = isBrowser && colorMode === "dark";
  const nextMode = isDark ? "light" : "dark";
  const ariaLabel = translate(
    {
      message: "Switch to {mode} mode",
      id: "theme.colorToggle.ariaLabel",
      description: "The ARIA label for the color mode toggle",
    },
    { mode: nextMode },
  );

  return (
    <button
      type="button"
      className={
        className
          ? `clean-btn manual-nav-icon ${className}`
          : "clean-btn manual-nav-icon"
      }
      onClick={() => {
        setColorMode(nextMode);
      }}
      disabled={!isBrowser}
      aria-label={ariaLabel}
      title={ariaLabel}
    >
      <Icon icon={isDark ? Sun : Moon} size="md" />
    </button>
  );
}
