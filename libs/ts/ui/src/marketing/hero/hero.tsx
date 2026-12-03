import type { PartProps } from "@ui-sdk/react/primitive";
import { useId, type ReactNode } from "react";
import { Section, SectionHeading } from "../section";
import styles from "./hero.module.css";

export type HeroProps = Omit<PartProps<"section">, "title" | "children"> & {
  eyebrow?: string;
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  visual?: ReactNode;
};

export function Hero({
  eyebrow,
  title,
  description,
  actions,
  visual,
  ...props
}: HeroProps) {
  const titleId = useId();
  const hasVisual = visual != null && typeof visual !== "boolean";

  return (
    <Section {...props} titleId={titleId}>
      <div className={styles.layout}>
        <div className={styles.text}>
          <SectionHeading
            id={titleId}
            level={1}
            eyebrow={eyebrow}
            title={title}
            description={description}
          />
          {actions != null && <div className={styles.actions}>{actions}</div>}
        </div>
        {hasVisual && <div className={styles.visual}>{visual}</div>}
      </div>
    </Section>
  );
}
