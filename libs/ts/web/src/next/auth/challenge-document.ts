export type ChallengeProvider = "turnstile" | "hcaptcha";

export type ChallengeDelivery = {
  nonce?: string;
  softNavigation: boolean;
};

let grant: { provider: ChallengeProvider; nonce: string } | undefined;
let reloading = false;

export function challengeDocumentNonce(
  provider: ChallengeProvider,
  delivery: ChallengeDelivery | undefined,
): string | undefined {
  if (delivery?.nonce) grant = { provider, nonce: delivery.nonce };
  if (grant?.provider === provider) return grant.nonce;
  if (!delivery?.softNavigation || reloading) return;

  // Apply the auth page's referrer policy before fetching its document.
  const referrer = document.createElement("meta");
  referrer.name = "referrer";
  referrer.content = "strict-origin";
  document.head.append(referrer);
  reloading = true;
  window.addEventListener(
    "pageshow",
    () => {
      reloading = false;
    },
    { once: true },
  );
  window.location.reload();
}

export function challengeDocumentPending(): boolean {
  return reloading;
}
