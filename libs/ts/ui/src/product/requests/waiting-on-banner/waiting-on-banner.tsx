import { personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { partClassName } from "../../../styles/part-class-name";
import { StatusLabel } from "../../shared/status-label";
import styles from "./waiting-on-banner.module.css";

export type WaitingOnBannerStatus =
  | {
      state: "waiting";
      who: string;
      /** The host sets this when the recipient is the current viewer. */
      forViewer?: boolean;
      age: string;
      message: string;
    }
  | {
      state: "answered";
      time: string;
      answer: string;
    };

export type WaitingOnBannerProps = Omit<PartProps<"div">, "children"> & {
  status: WaitingOnBannerStatus;
  size?: "default" | "phone";
  /** Play the settling transition when the host records a web answer. */
  settling?: boolean;
  answeredLabel?: (answer: string) => string;
};

export function WaitingOnBanner({
  status,
  size = "default",
  settling = false,
  answeredLabel,
  className,
  render,
  ...props
}: WaitingOnBannerProps) {
  const t = useTranslations();
  const formatAnswered =
    answeredLabel ??
    ((answer: string) =>
      t("ui.compositions.waitingOnBanner.answeredOnWeb", { answer }));
  const waiting = status.state === "waiting";
  const variant = waiting ? (status.forViewer ? "you" : "other") : "answered";

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.banner, className),
        "data-variant": variant,
        "data-size": size,
        "data-settling": variant === "answered" && settling ? "" : undefined,
        role: "status",
        children: (
          <>
            <StatusLabel
              object="request"
              state={status.state}
              who={waiting ? status.who : undefined}
              viewer={
                waiting && status.forViewer ? status.who.trim() : undefined
              }
              className={styles.chip}
            />
            <span className={styles.age}>
              {waiting ? status.age : status.time}
            </span>
            <span className={styles.message}>
              {waiting ? status.message : formatAnswered(status.answer)}
            </span>
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export type WaitingOnRecipient = {
  id: string;
  name: string;
  detail: string;
  state: "waiting" | "approved";
};

export type WaitingOnRecipientsProps = Omit<PartProps<"div">, "children"> & {
  title: string;
  recipients: readonly WaitingOnRecipient[];
};

export function WaitingOnRecipients({
  title,
  recipients,
  className,
  render,
  ...props
}: WaitingOnRecipientsProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.recipients, className),
        children: (
          <>
            <p className={styles.title}>{title}</p>
            <ul className={styles.people} role="list">
              {recipients.map(({ id, name, detail, state }) => (
                <li key={id} className={styles.person}>
                  <Avatar aria-hidden="true">
                    <AvatarFallback>{personInitials(name, 1)}</AvatarFallback>
                  </Avatar>
                  <span className={styles.who}>
                    <b>{name}</b>
                    <span className={styles.detail}>{detail}</span>
                  </span>
                  <StatusLabel
                    className={styles.recipientChip}
                    object="request"
                    state={state}
                    who={name}
                  />
                </li>
              ))}
            </ul>
          </>
        ),
      },
      props,
    ),
    render,
  );
}
