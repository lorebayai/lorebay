"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import { useReveal } from "../reveal/use-reveal";
import styles from "./sequence.module.css";

export type SequenceProps = PartProps<"div">;

export function Sequence({ className, render, ...props }: SequenceProps) {
  const { ref, revealProps } = useReveal();
  const own = {
    ref,
    className: partClassName(styles.sequence, className),
    ...revealProps,
  };
  return renderElement("div", mergeProps(own, props), render);
}
