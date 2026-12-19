import { Card, type CardProps } from "../card";
import { Tray, TrayHeader } from "./tray";
import type { LucideIcon } from "lucide-react";
import { useId, type ReactNode } from "react";
import styles from "./settings-tray.module.css";

export function SettingsTray({
  heading,
  description,
  icon,
  children,
  actions,
  cardClassName,
  cardSize,
  trayClassName,
}: {
  heading: ReactNode;
  description?: string;
  icon?: LucideIcon;
  children: ReactNode;
  actions?: ReactNode;
  cardClassName?: string;
  cardSize?: CardProps["size"];
  trayClassName?: string;
}) {
  const titleId = useId();
  const descriptionId = description ? `${titleId}-description` : undefined;
  const title = <h2 id={titleId}>{heading}</h2>;
  return (
    <Tray
      aria-labelledby={titleId}
      aria-describedby={descriptionId}
      className={trayClassName}
    >
      <TrayHeader
        icon={icon}
        heading={title}
        actions={actions}
        fullWidthPhoneAction
        style={description ? { rowGap: "var(--space-3xs)" } : undefined}
        render={
          description
            ? ({ children, ...header }) => (
                <header {...header}>
                  {children}
                  <p id={descriptionId} className={styles.description}>
                    {description}
                  </p>
                </header>
              )
            : undefined
        }
      />
      <Card
        className={[styles.card, cardClassName].filter(Boolean).join(" ")}
        size={cardSize}
      >
        {children}
      </Card>
    </Tray>
  );
}
