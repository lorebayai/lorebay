import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Card } from "../card";
import { Tray, TrayHeader } from "../tray";
import styles from "./radio-group-examples.module.css";

export function RadioExampleFrame({
  children,
  heading,
  icon,
  phone = false,
  controls,
  renderPhone,
}: {
  children: ReactNode;
  heading: string;
  icon: LucideIcon;
  phone?: boolean;
  controls?: ReactNode;
  renderPhone?: (body: ReactNode) => ReactNode;
}) {
  const Controls = renderPhone ? "aside" : "div";
  const stage = (
    <div
      className={styles.stage}
      data-size={phone ? "phone" : "default"}
      data-embedded={Boolean(renderPhone) || undefined}
    >
      <Tray>
        <TrayHeader heading={<h2>{heading}</h2>} icon={icon} />
        <Card
          className={styles.sheet}
          render={
            <form
              onSubmit={(event) => {
                event.preventDefault();
              }}
            />
          }
        >
          {children}
        </Card>
      </Tray>
    </div>
  );
  return (
    <div className={styles.example}>
      {controls && (
        <Controls
          className={styles.controls}
          aria-label={renderPhone ? "Story controls" : undefined}
        >
          {controls}
        </Controls>
      )}
      {renderPhone ? renderPhone(stage) : stage}
    </div>
  );
}
