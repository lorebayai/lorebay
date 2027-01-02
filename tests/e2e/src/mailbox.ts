import { at } from "./address";

export type AuthConfirmationKind =
  "sign_up" | "sign_in" | "recovery" | "email_change";

interface MailpitSummary {
  readonly ID: string;
  readonly To?: readonly { readonly Address: string }[];
}

interface MailpitMessage {
  readonly HTML?: string;
  readonly Text?: string;
}

const htmlAmpersand = /&(?:amp|#0*38|#x0*26);/giu;
const urlPattern = /https?:\/\/[^\s"'<>]+/gu;

function unescapeHtmlAmpersands(html: string): string {
  return html.replace(htmlAmpersand, "&");
}

function parseConfirmUrl(
  raw: string,
  kind: AuthConfirmationKind,
): string | undefined {
  for (const candidate of [raw, raw.replace(/[.,;:)>]+$/u, "")]) {
    const parsed = URL.parse(candidate);
    if (
      parsed &&
      /\/auth\/confirm$/u.test(parsed.pathname) &&
      parsed.searchParams.get("kind") === kind &&
      parsed.searchParams.get("code")
    ) {
      return candidate;
    }
  }
  return undefined;
}

function extractAuthConfirmUrl(
  message: MailpitMessage,
  kind: AuthConfirmationKind,
): string | undefined {
  const bodies = [
    message.HTML ? unescapeHtmlAmpersands(message.HTML) : "",
    message.Text ?? "",
  ];
  for (const body of bodies) {
    for (const match of body.matchAll(urlPattern)) {
      const url = parseConfirmUrl(match[0], kind);
      if (url !== undefined) return url;
    }
  }
  return undefined;
}

/** Reads Mailpit-compatible email deliveries for unique journey recipients without repeating consumed messages. */
export class MailboxReader {
  private readonly consumed = new Set<string>();

  constructor(private readonly url: string) {}

  /** Marks messages already in the mailbox for `recipient` as consumed before triggering a new email. */
  async ignoreExisting(recipient: string): Promise<void> {
    for (const message of await this.messagesFor(recipient)) {
      this.consumed.add(message.ID);
    }
  }

  /** Polls until a new `/auth/confirm` link of `kind` arrives for `recipient`, then marks that message consumed. */
  async waitForConfirmLink(
    recipient: string,
    kind: AuthConfirmationKind,
    timeoutMs = 60_000,
  ): Promise<{ readonly messageId: string; readonly url: string }> {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const hits = [...(await this.messagesFor(recipient))].reverse();
      for (const hit of hits) {
        if (this.consumed.has(hit.ID)) continue;
        const res = await fetch(at(this.url, `api/v1/message/${hit.ID}`));
        if (!res.ok) {
          await res.body?.cancel();
          continue;
        }
        const message = (await res.json()) as MailpitMessage;
        const url = extractAuthConfirmUrl(message, kind);
        if (url !== undefined) {
          this.consumed.add(hit.ID);
          return { messageId: hit.ID, url };
        }
      }
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
    throw new Error(`Timed out waiting for ${kind} email to ${recipient}`);
  }

  private async messagesFor(
    recipient: string,
  ): Promise<readonly MailpitSummary[]> {
    const search = at(
      this.url,
      `api/v1/search?${new URLSearchParams({ query: `to:${recipient}`, limit: "50" }).toString()}`,
    );
    let res = await fetch(search);
    if (res.status === 404 || res.status === 501) {
      await res.body?.cancel();
      res = await fetch(at(this.url, "api/v1/messages?limit=100"));
    }
    if (!res.ok) {
      await res.body?.cancel();
      return [];
    }
    const data = (await res.json()) as {
      readonly messages?: readonly MailpitSummary[];
    };
    const target = recipient.toLowerCase();
    return (data.messages ?? []).filter((message) =>
      message.To?.some((to) => to.Address.toLowerCase() === target),
    );
  }
}
