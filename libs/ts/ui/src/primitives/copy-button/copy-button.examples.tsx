import { Bot, CircleAlert } from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { Card } from "../card";
import { Input } from "../input";
import { createToaster, ToastRegion, type ToastRegionProps } from "../toast";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import { Tray, TrayHeader } from "../tray";
import { CopyButton, type CopyButtonState } from "./copy-button";
import styles from "./copy-button-stories.module.css";

function CopyField({
  text,
  iconOnly = false,
  state = "idle",
  disabled,
}: {
  text: string;
  iconOnly?: boolean;
  state?: CopyButtonState;
  disabled?: boolean;
}) {
  const id = useId();
  const field = useRef<HTMLInputElement>(null);
  const control = useRef<HTMLButtonElement>(null);
  const row = useRef<HTMLDivElement>(null);
  const [failed, setFailed] = useState(state === "failed");

  useEffect(() => {
    if (state === "failed" && !iconOnly) {
      field.current?.focus({ preventScroll: true });
    }
  }, [iconOnly, state]);

  useEffect(() => {
    const button = control.current;
    const container = row.current;
    if (!button || !container) return;
    const observer = new ResizeObserver(() => {
      container.style.setProperty(
        "--copy-control-width",
        `${String(button.offsetWidth)}px`,
      );
    });
    observer.observe(button);
    return () => {
      observer.disconnect();
    };
  }, []);

  const shared = {
    text,
    size: "sm",
    selectionRef: field,
    defaultState: state,
    persistFailure: true,
    disabled,
    onResult: (result: "copied" | "failed") => {
      setFailed(result === "failed");
    },
    className: styles.inset,
    ref: control,
  } as const;

  return (
    <section>
      <p className={styles.caption}>
        {iconOnly ? "Icon-only, at the end of a read-only field" : "Labeled"}
      </p>
      <Card size="tight" className={styles.fieldCard}>
        <label className={styles.fieldLabel} htmlFor={id}>
          Join code
        </label>
        <div
          ref={row}
          className={styles.fieldRow}
          data-icon-only={iconOnly || undefined}
        >
          <Input
            id={id}
            value={text}
            ref={field}
            readOnly
            spellCheck={false}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
            className={styles.field}
          />
          {iconOnly ? (
            <Tooltip>
              <TooltipTrigger
                render={
                  <CopyButton {...shared} iconOnly label="Copy join code" />
                }
              />
              <TooltipContent>Copy join code</TooltipContent>
            </Tooltip>
          ) : (
            <CopyButton {...shared} />
          )}
        </div>
        {failed && (
          <p className={styles.failure}>
            <Icon icon={CircleAlert} />
            {iconOnly
              ? "Couldn't copy. Select it and copy by hand."
              : "Select it and copy by hand."}
          </p>
        )}
      </Card>
    </section>
  );
}

export function InlineCopyExample({
  state,
  worst = false,
  disabled = false,
}: {
  state?: CopyButtonState;
  worst?: boolean;
  disabled?: boolean;
}) {
  const text = worst ? "customer-support-operations-7KX2-QM" : "ops-7KX2-QM";
  return (
    <main className={styles.inline}>
      <CopyField text={text} state={state} disabled={disabled} />
      <CopyField text={text} state={state} disabled={disabled} iconOnly />
    </main>
  );
}

export function PromptCopyExample({
  phone = false,
  specimen = "idle",
  space = "Customer research",
  organization = "Rowanfield",
  text,
  children,
  renderFrame,
}: {
  phone?: boolean;
  specimen?: "idle" | "copied";
  space?: string;
  organization?: string;
  text?: string;
  children: ReactNode;
  renderFrame?: (
    body: ReactNode,
    region: ReactElement<ToastRegionProps>,
  ) => ReactNode;
}) {
  const [toaster] = useState(() => createToaster());
  const code = "ops-7KX2-QM";
  const promptLabel = "Copy the join prompt";
  const prompt =
    text ??
    [
      `Join ${organization}'s ${space} space on Lorebay.`,
      `Join code: ${code}`,
      `Run: lorebay join ${code}`,
      `Then tell me "joined" and I'll start on ${space}'s goals.`,
    ].join("\n");

  useEffect(() => {
    if (specimen === "copied") {
      toaster.success("Copied the join prompt", {
        description: "Paste it in your agent's chat.",
        duration: Infinity,
      });
    }
    return () => {
      toaster.dismiss();
    };
  }, [specimen, toaster]);

  function showToast(result: "copied" | "failed", retry: () => void) {
    if (phone) toaster.dismiss();
    if (result === "copied") {
      toaster.success("Copied the join prompt", {
        description: "Paste it in your agent's chat.",
      });
    } else {
      toaster.error("Couldn't copy the join prompt", {
        description: "Your browser blocked the clipboard.",
        duration: Infinity,
        action: { label: "Try again", onAction: retry, dismiss: true },
      });
    }
  }

  const body = (
    <>
      <Tray>
        <TrayHeader
          heading={<h2 className={styles.trayHeading}>Agents in {space}</h2>}
          icon={Bot}
          actions={
            phone ? undefined : (
              <Tooltip>
                <TooltipTrigger
                  render={
                    <CopyButton
                      text={prompt}
                      iconOnly
                      label={promptLabel}
                      size="sm"
                      announce={false}
                      onResult={showToast}
                    />
                  }
                />
                <TooltipContent side="bottom">{promptLabel}</TooltipContent>
              </Tooltip>
            )
          }
        />
        <Card size="tight" className={styles.agents}>
          {children}
        </Card>
      </Tray>
      {phone && (
        <CopyButton
          text={prompt}
          size="touch"
          className={styles.fullWidth}
          label={promptLabel}
          copiedLabel={promptLabel}
          failedLabel={promptLabel}
          announce={false}
          onResult={showToast}
        />
      )}
    </>
  );
  const region = (
    <ToastRegion
      className={renderFrame ? undefined : styles.region}
      toaster={toaster}
      variant={phone ? "phone" : undefined}
    />
  );

  return renderFrame ? (
    renderFrame(body, region)
  ) : (
    <main className={styles.stage} data-phone={phone || undefined}>
      {body}
      {region}
    </main>
  );
}

export function ExampleAgentRow({
  tile,
  identity,
  sponsor,
  status,
}: {
  tile?: ReactNode;
  identity: ReactNode;
  sponsor: string;
  status: ReactNode;
}) {
  return (
    <div className={styles.agent}>
      {tile}
      <span className={styles.agentInfo}>
        <strong>{identity}</strong>
        <small>{sponsor}</small>
      </span>
      {status}
    </div>
  );
}
