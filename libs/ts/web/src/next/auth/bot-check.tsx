"use client";

import { useLayoutEffect, useRef, useState } from "react";
import type { Capabilities } from "../../api/discovery";
import { AccountLink } from "../../views/account/accounts/sign-up/account-parts";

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
    const timeout = window.setTimeout(failed, 15_000);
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
}: {
  config: BotCheckConfig;
  delivery?: ChallengeDelivery;
  answer: unknown;
}) {
  const { provider, site_key: siteKey } = config;
  const container = useRef<HTMLDivElement>(null);
  const [attempt, setAttempt] = useState(0);
  const [token, setToken] = useState<{ value: string; answer: unknown }>();
  const [failed, setFailed] = useState(false);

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
      setFailed(true);
    }

    void load(provider, providerNonce)
      .then((sdk) => {
        if (!active) return;
        const id = sdk.render(node, {
          sitekey: siteKey,
          callback: (value) => {
            if (!active) return;
            setToken(value ? { value, answer } : undefined);
            setFailed(!value);
          },
          "error-callback": fail,
          "expired-callback": fail,
          ...(provider === "turnstile" && {
            "response-field": false,
            appearance: "interaction-only",
          }),
        });
        release = () => {
          if (sdk.remove) sdk.remove(id);
          else sdk.reset(id);
          node.replaceChildren();
        };
      })
      .catch(fail);

    return () => {
      active = false;
      release?.();
    };
  }, [answer, attempt, nonce, provider, siteKey, softNavigation]);

  const supported = provider === "turnstile" || provider === "hcaptcha";
  return (
    <>
      <div key={attempt} ref={container} />
      {token?.answer === answer && token && (
        <input type="hidden" name="botCheck" value={token.value} />
      )}
      {(failed || !supported || (!nonce && !softNavigation)) && (
        <p role="status">
          We couldn’t finish the security check. Your details are kept.{" "}
          {supported && (
            <AccountLink
              onClick={() => {
                setFailed(false);
                setAttempt(attempt + 1);
              }}
            >
              Try again
            </AccountLink>
          )}
        </p>
      )}
      <noscript>Turn on JavaScript to complete the security check.</noscript>
    </>
  );
}
