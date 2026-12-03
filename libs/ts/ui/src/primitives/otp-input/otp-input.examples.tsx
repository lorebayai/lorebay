import { createOTPInputController } from "@ui-sdk/react/otp-input";
import { Delete } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import storyStyles from "./otp-input-stories.module.css";
import { OtpInput, type OtpInputProps, type OtpInputStatus } from "./otp-input";
import styles from "./otp-input.module.css";

export const demoAppCode = "246810";
export const demoBackupCode = "4f7k-2m9q";
export const appCodePrompt =
  "Enter the 6-digit code from your authenticator app.";

function useExampleCheck(expected: string, initialStatus: OtpInputStatus) {
  const [status, setStatus] = useState(initialStatus);
  const attempts = useRef(0);
  const pending = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => {
    return () => {
      clearTimeout(pending.current);
    };
  }, []);

  function edit() {
    if (status === "wrong") setStatus("idle");
  }

  function verify(code: string) {
    if (
      pending.current !== undefined ||
      status === "done" ||
      status === "locked"
    )
      return;

    setStatus("verifying");
    pending.current = setTimeout(() => {
      pending.current = undefined;
      if (code === expected) {
        setStatus("done");
        return;
      }

      attempts.current += 1;
      setStatus(
        expected === demoAppCode && attempts.current === 5 ? "locked" : "wrong",
      );
    }, 600);
  }

  return { status, edit, verify };
}

export function useBackupCodeExample(initialStatus: OtpInputStatus) {
  return useExampleCheck(demoBackupCode, initialStatus);
}

type AppCodeExampleProps = Pick<
  OtpInputProps,
  | "aria-labelledby"
  | "autoFocus"
  | "size"
  | "controller"
  | "disabled"
  | "defaultValue"
> & {
  initialStatus?: OtpInputStatus;
  wrongMessage?: string;
};

export function AppCodeExample({
  initialStatus = "idle",
  wrongMessage,
  defaultValue = "",
  ...props
}: AppCodeExampleProps) {
  const { status, edit, verify } = useExampleCheck(demoAppCode, initialStatus);
  const locked = status === "locked";
  const input = useRef<HTMLDivElement>(null);
  const pendingCommit = useRef<{ code: string } | null>(null);
  const [commit, setCommit] = useState<{ code: string } | null>(null);
  const verifyCommit = useEffectEvent((entry: { code: string }) => {
    if (pendingCommit.current !== entry) return;
    pendingCommit.current = null;
    verify(entry.code);
  });

  useLayoutEffect(() => {
    if (!commit) return;

    const digits = input.current?.getElementsByClassName(styles.land ?? "");
    const animations = Array.from(digits ?? []).flatMap((digit) =>
      digit.getAnimations(),
    );
    if (!animations.length) {
      verifyCommit(commit);
      return;
    }

    let mounted = true;
    void Promise.allSettled(
      animations.map((animation) => animation.finished),
    ).then(() => {
      if (mounted) verifyCommit(commit);
    });
    return () => {
      mounted = false;
    };
  }, [commit]);

  return (
    <OtpInput
      {...props}
      ref={input}
      key={locked ? "locked" : "entry"}
      defaultValue={locked ? "" : defaultValue}
      status={status}
      message={
        status === "locked"
          ? "Too many tries. Try again in 5 min."
          : status === "wrong"
            ? wrongMessage
            : undefined
      }
      onValueChange={() => {
        pendingCommit.current = null;
        setCommit(null);
        edit();
      }}
      onValueCommit={(code) => {
        const entry = { code };
        pendingCommit.current = entry;
        setCommit(entry);
      }}
    />
  );
}

export function PhoneCodeExample({
  renderFrame,
}: {
  renderFrame?: (body: ReactNode, keypad: ReactNode) => ReactNode;
}) {
  const form = useRef<HTMLDivElement>(null);
  const labelId = useId();
  const [code] = useState(createOTPInputController);

  function edit(digit: string) {
    const input = form.current?.querySelector("input");
    if (!input || input.readOnly || input.disabled) return;

    const value = code.getValue();
    const focused = input.matches(":focus");
    const start = focused
      ? (input.selectionStart ?? value.length)
      : value.length;
    const end = focused ? (input.selectionEnd ?? value.length) : value.length;
    const from = !digit && start === end ? Math.max(0, start - 1) : start;
    const next = value.slice(0, from) + digit + value.slice(end);
    if (code.setValue(next) && focused && next.length < 6) {
      input.setSelectionRange(from + digit.length, from + digit.length);
    }
  }

  function offer() {
    const input = form.current?.querySelector("input");
    if (!input || input.readOnly || input.disabled) return;
    code.setValue(demoAppCode, {
      reason: "input-change",
      event: new InputEvent("input", {
        data: demoAppCode,
        inputType: "insertReplacementText",
      }),
    });
  }

  const body = (
    <div className={storyStyles.phoneBody} ref={form}>
      <p id={labelId}>{appCodePrompt}</p>
      <AppCodeExample
        aria-labelledby={labelId}
        size="phone"
        controller={code}
      />
    </div>
  );

  const keypad = (
    <div
      className={storyStyles.keypad}
      onPointerDown={(event) => {
        event.preventDefault();
      }}
    >
      <button className={storyStyles.offer} type="button" onClick={offer}>
        <small>From Passwords</small>
        <b>{demoAppCode}</b>
      </button>
      <div className={storyStyles.keys}>
        {"1234567890".split("").map((digit) => (
          <button
            className={storyStyles.key}
            data-zero={digit === "0" || undefined}
            key={digit}
            type="button"
            onClick={() => {
              edit(digit);
            }}
          >
            {digit}
          </button>
        ))}
        <button
          className={storyStyles.delete}
          type="button"
          aria-label="Delete digit"
          onClick={() => {
            edit("");
          }}
        >
          <Icon icon={Delete} size="md" />
        </button>
      </div>
    </div>
  );

  return renderFrame ? (
    renderFrame(body, keypad)
  ) : (
    <main className={storyStyles.phone}>
      <header className={storyStyles.phoneHeader}>
        <h2>Two-step sign-in</h2>
      </header>
      {body}
      {keypad}
    </main>
  );
}
