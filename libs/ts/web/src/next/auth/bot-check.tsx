"use client";

import { useLocale, useTranslations } from "#translator";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import type { Capabilities } from "../../api/discovery";
import { languageVendorCodes } from "../../language-options";
import { useWebSettings } from "../../shell/web-settings";
import {
  AccountAlert,
  type AuthChallenge,
} from "../../views/account/accounts/sign-up/account-parts";

import {
  challengeDocumentNonce,
  type ChallengeDelivery,
  type ChallengeProvider as Provider,
} from "./challenge-document";

export type BotCheckConfig = NonNullable<Capabilities["bot_check"]>;

type WidgetOptions = {
  sitekey: string;
  language?: string;
  hl?: string;
  callback: (token: string) => void;
  "error-callback": () => void;
  "expired-callback": () => void;
  "before-interactive-callback"?: () => void;
  "unsupported-callback"?: () => void;
  "response-field"?: boolean;
  appearance?: "interaction-only";
};

type Widget = {
  render: (node: HTMLElement, options: WidgetOptions) => string;
  reset: (id: string) => void;
  remove?: (id: string) => void;
};

type HeldPress = {
  answer: unknown;
  form: HTMLFormElement;
  submitter: HTMLElement | null;
};

declare global {
  interface Window {
    turnstile?: Widget;
    hcaptcha?: Widget;
    lorebayBotCheckReady?: () => void;
  }
}

const scripts: Record<Provider, string> = {
  turnstile: "https://challenges.cloudflare.com/turnstile/v0/api.js",
  hcaptcha: "https://js.hcaptcha.com/1/api.js",
};
const loads = new Map<Provider, Promise<Widget>>();

function load(
  provider: Provider,
  nonce: string,
  answerTimeoutMs: number,
): Promise<Widget> {
  const running = loads.get(provider);
  if (running) return running;
  const script = document.createElement("script");
  const url = new URL(scripts[provider]);
  // These parameters belong to the challenge SDK, outside the web route table.
  url.search = new URLSearchParams({
    render: "explicit",
    onload: "lorebayBotCheckReady",
    ...(provider === "hcaptcha" && { recaptchacompat: "off" }),
  }).toString();
  const promise = new Promise<Widget>((resolve, reject) => {
    const timeout = window.setTimeout(failed, answerTimeoutMs);
    function failed() {
      window.clearTimeout(timeout);
      script.remove();
      reject(new Error("The security check did not load."));
    }
    window.lorebayBotCheckReady = () => {
      const widget = window[provider];
      if (!widget) return;
      window.clearTimeout(timeout);
      resolve(widget);
    };
    script.nonce = nonce;
    script.async = true;
    script.src = url.href;
    script.addEventListener("error", failed, { once: true });
    document.head.append(script);
  }).catch((error: unknown) => {
    loads.delete(provider);
    throw error;
  });
  loads.set(provider, promise);
  return promise;
}

type BotCheckProps = {
  config: BotCheckConfig;
  delivery?: ChallengeDelivery;
  answer: unknown;
  /** True where `answer` refuses the check, so the page offers Try again while the next check runs. */
  refused?: boolean;
  /** The IDs of the page's other forms that post the token. */
  forms?: readonly string[];
  /** Reports a check that runs unseen, was refused, failed or can't run, and a retry that passed; otherwise undefined. */
  onChallenge: (challenge: AuthChallenge | undefined) => void;
  /** Gives `answer` once this check reports a failure or a refusal itself, so the answer's own sentence is out of date. */
  onFail: (answer: unknown) => void;
};

export function BotCheck(props: BotCheckProps) {
  const locale = useLocale();
  const [waiting, setWaiting] = useState<{ answer: unknown }>();
  const heldRef = useRef<HeldPress>(null);
  const drop = useCallback(() => {
    heldRef.current = null;
    setWaiting(undefined);
  }, []);
  // Remounting resets widget state and timers while keeping a held press across locale switches.
  return (
    <BotCheckWidget
      key={locale}
      {...props}
      locale={locale}
      waiting={waiting}
      setWaiting={setWaiting}
      heldRef={heldRef}
      drop={drop}
    />
  );
}

function BotCheckWidget({
  config,
  delivery,
  answer,
  refused = false,
  forms = [],
  onChallenge,
  onFail,
  locale,
  waiting,
  setWaiting,
  heldRef,
  drop,
}: BotCheckProps & {
  locale: string;
  waiting: { answer: unknown } | undefined;
  setWaiting: Dispatch<SetStateAction<{ answer: unknown } | undefined>>;
  heldRef: RefObject<HeldPress | null>;
  drop: () => void;
}) {
  const botCheckWaitMs = useWebSettings().forms.botCheckWaitMs;
  const { provider, site_key: siteKey } = config;
  const container = useRef<HTMLDivElement>(null);
  const [attempt, setAttempt] = useState(0);
  const [settled, setSettled] = useState<{ answer: unknown }>();
  const [token, setToken] = useState<{ value: string; answer: unknown }>();
  const [failure, setFailure] = useState<{ answer: unknown }>();
  const [retried, setRetried] = useState<{
    answer: unknown;
    asking?: boolean;
  }>();
  const [interactive, setInteractive] = useState<{ answer: unknown }>();

  const { nonce, softNavigation = false } = delivery ?? {};

  useLayoutEffect(() => {
    const node = container.current;
    if (!node || (provider !== "turnstile" && provider !== "hcaptcha")) return;
    const providerNonce = challengeDocumentNonce(provider, {
      nonce,
      softNavigation,
    });
    if (!providerNonce) return;
    let active = true;
    let asked = false;
    let release: (() => void) | undefined;
    function fail() {
      if (!active) return;
      drop();
      setToken(undefined);
      setFailure({ answer });
    }
    function ask() {
      if (!active) return;
      asked = true;
      setFailure(undefined);
      setInteractive({ answer });
      setRetried((retry) => retry && { ...retry, asking: true });
    }
    function renew() {
      if (!active) return;
      asked = false;
      drop();
      setToken(undefined);
      setInteractive(undefined);
      setRetried(undefined);
    }

    void load(provider, providerNonce, botCheckWaitMs)
      .then((sdk) => {
        if (!active) return;
        const vendor = languageVendorCodes[locale];
        const id = sdk.render(node, {
          sitekey: siteKey,
          ...(provider === "turnstile" &&
            vendor && { language: vendor.turnstile }),
          ...(provider === "hcaptcha" && vendor && { hl: vendor.hcaptcha }),
          callback: (value) => {
            if (!active) return;
            if (!value) drop();
            setToken(value ? { value, answer } : undefined);
            setFailure(value ? undefined : { answer });
            // A person who did what the check asked needs to know it passed.
            if (value && refused && asked) {
              setSettled({ answer });
              setRetried({ answer, asking: true });
            }
          },
          "error-callback": fail,
          // Turnstile renews an expired token itself; hCaptcha needs the person again.
          "expired-callback": provider === "turnstile" ? renew : fail,
          ...(provider === "turnstile" && {
            "before-interactive-callback": ask,
            "unsupported-callback": fail,
            "response-field": false,
            appearance: "interaction-only",
          }),
        });
        release = () => {
          if (sdk.remove) sdk.remove(id);
          else sdk.reset(id);
          node.replaceChildren();
        };
        // hCaptcha's box always asks the person, and no callback says so.
        if (provider === "hcaptcha") ask();
      })
      .catch(fail);

    return () => {
      active = false;
      release?.();
    };
  }, [
    answer,
    attempt,
    botCheckWaitMs,
    drop,
    locale,
    nonce,
    provider,
    refused,
    siteKey,
    softNavigation,
  ]);

  const canRun =
    (provider === "turnstile" || provider === "hcaptcha") &&
    (Boolean(nonce) || softNavigation);
  const passed = token !== undefined && token.answer === answer;
  const failed = failure !== undefined && failure.answer === answer;
  // Unseen: only Turnstile runs by itself, until it asks the person.
  const running =
    canRun &&
    provider === "turnstile" &&
    !passed &&
    !failed &&
    interactive?.answer !== answer;
  let state: AuthChallenge["state"] | undefined;
  if (failed || !canRun) state = "failed";
  else if (retried !== undefined && retried.answer === answer) {
    if (passed) state = "ready";
    else if (!retried.asking) state = "checking";
  } else if (running && waiting?.answer === answer) state = "waiting";
  else if (refused && settled?.answer !== answer) state = "refused";
  else if (running) state = "running";

  // A widget can stay silent while a retry or a held press waits for it.
  useEffect(() => {
    if (state !== "checking" && state !== "waiting") return;
    const timeout = window.setTimeout(() => {
      drop();
      setFailure({ answer });
    }, botCheckWaitMs);
    return () => {
      window.clearTimeout(timeout);
    };
  }, [answer, botCheckWaitMs, drop, state]);

  useLayoutEffect(() => {
    if (failed || state === "refused") onFail(answer);
    onChallenge(
      state && {
        state,
        onRetry: canRun
          ? () => {
              drop();
              setToken(undefined);
              setFailure(undefined);
              setInteractive(undefined);
              setRetried({ answer });
              setSettled({ answer });
              setAttempt((previous) => previous + 1);
            }
          : undefined,
        hold: running
          ? (form, submitter) => {
              heldRef.current = { answer, form, submitter };
              setWaiting({ answer });
              setSettled({ answer });
            }
          : undefined,
      },
    );
  }, [
    answer,
    canRun,
    drop,
    failed,
    heldRef,
    onChallenge,
    onFail,
    running,
    setWaiting,
    state,
  ]);

  useLayoutEffect(() => {
    const press = heldRef.current;
    if (!press || press.answer !== answer) return;
    // No press is kept for a box to tick: it goes as it is, and is refused with Try again.
    if (!passed && interactive?.answer !== answer) return;
    heldRef.current = null;
    // The page learns the new state in this commit; until then "Send it again" is not a submit button.
    queueMicrotask(() => {
      if (press.form.isConnected) press.form.requestSubmit(press.submitter);
    });
  }, [answer, heldRef, interactive, passed, waiting]);

  useLayoutEffect(
    () => () => {
      onChallenge(undefined);
    },
    [onChallenge],
  );

  return (
    <>
      <div
        key={attempt}
        ref={container}
        data-check-open={!passed || undefined}
      />
      {passed &&
        [undefined, ...forms].map((form) => (
          <input
            key={form ?? ""}
            type="hidden"
            form={form}
            name="botCheck"
            value={token.value}
          />
        ))}
      <noscript>
        <NoScriptCheckAlert />
      </noscript>
    </>
  );
}

function NoScriptCheckAlert() {
  const t = useTranslations();
  return (
    <AccountAlert notice={{ message: t("web.account.botCheck.noScript") }} />
  );
}
