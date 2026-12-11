"use client";

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Capabilities } from "../../api/discovery";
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
const answerTimeout = 15_000;

function load(provider: Provider, nonce: string): Promise<Widget> {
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
    const timeout = window.setTimeout(failed, answerTimeout);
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

export function BotCheck({
  config,
  delivery,
  answer,
  onChallenge,
  onFail,
}: {
  config: BotCheckConfig;
  delivery?: ChallengeDelivery;
  answer: unknown;
  /** Reports a check that failed or can't run, and a retry that runs unseen or has passed; otherwise undefined. */
  onChallenge: (challenge: AuthChallenge | undefined) => void;
  /** Gives `answer` once a check that ran after it fails, so its own refusal of a check is out of date. */
  onFail: (answer: unknown) => void;
}) {
  const { provider, site_key: siteKey } = config;
  const container = useRef<HTMLDivElement>(null);
  const [attempt, setAttempt] = useState(0);
  const [token, setToken] = useState<{ value: string; answer: unknown }>();
  const [failure, setFailure] = useState<{ answer: unknown }>();
  const [retried, setRetried] = useState<{
    answer: unknown;
    asking?: boolean;
  }>();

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
    let release: (() => void) | undefined;
    function fail() {
      if (!active) return;
      setToken(undefined);
      setFailure({ answer });
    }
    function ask() {
      if (!active) return;
      setFailure(undefined);
      setRetried((retry) => retry && { ...retry, asking: true });
    }
    function renew() {
      if (!active) return;
      setToken(undefined);
      setRetried(undefined);
    }

    void load(provider, providerNonce)
      .then((sdk) => {
        if (!active) return;
        const id = sdk.render(node, {
          sitekey: siteKey,
          callback: (value) => {
            if (!active) return;
            setToken(value ? { value, answer } : undefined);
            setFailure(value ? undefined : { answer });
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
  }, [answer, attempt, nonce, provider, siteKey, softNavigation]);

  const canRun =
    (provider === "turnstile" || provider === "hcaptcha") &&
    (Boolean(nonce) || softNavigation);
  const passed = token !== undefined && token.answer === answer;
  const failed = failure !== undefined && failure.answer === answer;
  let state: AuthChallenge["state"] | undefined;
  if (failed || !canRun) state = "failed";
  else if (retried !== undefined && retried.answer === answer) {
    if (passed) state = "ready";
    else if (!retried.asking) state = "checking";
  }

  // A widget can stay silent, and a running retry holds the form.
  useEffect(() => {
    if (state !== "checking") return;
    const timeout = window.setTimeout(() => {
      setFailure({ answer });
    }, answerTimeout);
    return () => {
      window.clearTimeout(timeout);
    };
  }, [answer, state]);

  useLayoutEffect(() => {
    if (failed) onFail(answer);
    onChallenge(
      state && {
        state,
        onRetry: canRun
          ? () => {
              setToken(undefined);
              setFailure(undefined);
              setRetried({ answer });
              setAttempt((previous) => previous + 1);
            }
          : undefined,
      },
    );
  }, [answer, canRun, failed, onChallenge, onFail, state]);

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
      {passed && <input type="hidden" name="botCheck" value={token.value} />}
      <noscript>
        <AccountAlert
          notice={{
            message: "Turn on JavaScript to complete the security check.",
          }}
        />
      </noscript>
    </>
  );
}
