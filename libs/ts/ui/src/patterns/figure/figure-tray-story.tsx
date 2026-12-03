import { Ellipsis, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Tray, TrayHeader } from "../../primitives/tray";

export function FigureTray({
  title,
  icon,
  cardClassName,
  children,
}: {
  title: string;
  icon: LucideIcon;
  cardClassName?: string;
  children: ReactNode;
}) {
  return (
    <Tray>
      <TrayHeader
        icon={icon}
        heading={<h3>{title}</h3>}
        actions={
          <IconButton icon={Ellipsis} label={`${title} options`} size="sm" />
        }
      />
      <Card className={cardClassName}>{children}</Card>
    </Tray>
  );
}
