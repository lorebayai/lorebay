import { useLayoutEffect, type ReactNode } from "react";

export function EnlargedText({ children }: { children: ReactNode }) {
  useLayoutEffect(() => {
    const root = document.documentElement;
    const previous = root.style.fontSize;
    root.style.fontSize = "200%";
    return () => {
      root.style.fontSize = previous;
    };
  }, []);
  return children;
}
