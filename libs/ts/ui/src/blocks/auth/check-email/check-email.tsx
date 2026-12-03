import { Seal } from "../../../brand/seal";
import { AuthPanel, type AuthPanelProps } from "../auth-panel";
import styles from "./check-email.module.css";

export type CheckEmailProps = Omit<AuthPanelProps, "picture">;

export function CheckEmail(props: CheckEmailProps) {
  return (
    <AuthPanel
      {...props}
      picture={
        <Seal pose="email-sent" size="moment" className={styles.picture} />
      }
    />
  );
}
