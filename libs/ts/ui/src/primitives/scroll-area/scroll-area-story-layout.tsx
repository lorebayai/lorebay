import { Folder } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Card } from "../card";
import { Link } from "../link";
import { Tray, TrayHeader } from "../tray";
import { ScrollArea, ScrollAreaContent, ScrollAreaViewport } from "./index";
import styles from "./scroll-area-stories.module.css";

export const phoneGlobals = { viewport: { value: "phone", isRotated: false } };

export function RecentFilesShelf({
  children,
  phone = false,
  embedded = false,
  dir,
  position = "start",
  variant = "peek",
  initiallyExpanded = false,
}: {
  children: ReactNode;
  phone?: boolean;
  embedded?: boolean;
  dir?: "ltr" | "rtl";
  position?: "start" | "middle" | "end";
  variant?: "peek" | "arrows";
  initiallyExpanded?: boolean;
}) {
  const [expanded, setExpanded] = useState(initiallyExpanded);
  const shelfId = useId();
  const labelId = useId();
  const viewportRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    if (position === "start") return;
    const frame = requestAnimationFrame(() => {
      const viewport = viewportRef.current;
      if (!viewport) return;
      const max = viewport.scrollWidth - viewport.clientWidth;
      const left = position === "end" ? max : max / 2;
      viewport.scrollTo({
        left: dir === "rtl" ? -left : left,
        behavior: "instant",
      });
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [dir, position]);

  const Frame = embedded ? "div" : "main";
  const Heading = embedded ? "h1" : "h2";
  return (
    <Frame
      className={phone ? styles.phone : styles.stage}
      data-embedded={embedded || undefined}
      dir={dir}
    >
      <Tray>
        <TrayHeader
          icon={Folder}
          heading={<Heading id={labelId}>Recent files</Heading>}
          actions={
            variant === "peek" && (
              <Link
                render={<button type="button" />}
                className={styles.seeAll}
                aria-controls={shelfId}
                aria-expanded={expanded}
                onClick={() => {
                  setExpanded((value) => !value);
                }}
              >
                {expanded ? "Show less" : "See all"}
              </Link>
            )
          }
        />
        <Card className={styles.sheet}>
          <ScrollArea
            variant={variant}
            expanded={expanded}
            className={styles.shelf}
          >
            <ScrollAreaViewport
              id={shelfId}
              aria-labelledby={labelId}
              ref={viewportRef}
            >
              <ScrollAreaContent render={<ul />}>{children}</ScrollAreaContent>
            </ScrollAreaViewport>
          </ScrollArea>
        </Card>
      </Tray>
    </Frame>
  );
}
