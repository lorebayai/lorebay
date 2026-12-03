import { Ellipsis, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Card } from "../card";
import { IconButton } from "../icon-button";
import { Tray, TrayHeader } from "../tray";

export function MeterStoryFrame({
  title,
  icon,
  children,
}: {
  title: string;
  icon: LucideIcon;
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
      <Card>{children}</Card>
    </Tray>
  );
}
