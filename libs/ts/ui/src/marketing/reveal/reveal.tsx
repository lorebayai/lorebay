"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import styles from "./reveal.module.css";
import { useReveal } from "./use-reveal";

export type RevealProps = PartProps<"div">;

export function Reveal({ className, render, ...props }: RevealProps) {
  const { ref, revealProps } = useReveal();
  const own = {
    ref,
    className: partClassName(styles.reveal, className),
    ...revealProps,
  };
  return renderElement("div", mergeProps(own, props), render);
}
