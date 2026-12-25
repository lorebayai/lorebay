import { randomUUID } from "node:crypto";

import type { Discovery } from "@lorebay/web/api";

import { at } from "../address";
import { expect, test, type Session } from "../fixtures";
import {
  asPerson,
  browserSignInNeeds,
  cliSignInNeeds,
  needsAll,
  needsWithRefusals,
  personAt,
  readProfile,
} from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { Shell } from "../pages/shell";
import { SignInPage } from "../pages/sign-in";
import { UnsubscribePage } from "../pages/unsubscribe";

async function readSettings(discovery: Discovery, session: Session) {
  const res = await asPerson(discovery, session, "v1/me/notification-settings");
  expect(res.status).toBe(200);
  return (await res.json()) as {
    waiting_on_you: string;
    digest: { frequency: string };
  };
}

async function patchSettings(
  discovery: Discovery,
  session: Session,
  body: Record<string, unknown>,
): Promise<void> {
  const res = await asPerson(
    discovery,
    session,
    "v1/me/notification-settings",
    {
      method: "PATCH",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    },
  );
  await res.body?.cancel();
  expect(res.status).toBe(200);
}

async function postOneClick(url: URL | string): Promise<number> {
  const res = await fetch(url, {
    method: "POST",
    credentials: "omit",
    redirect: "manual",
  });
  await res.body?.cancel();
  return res.status;
}

async function pollDigestLinks(
  mailboxUrl: string,
  recipientEmail: string,
  digestPeriodMs: number,
): Promise<{ footerUrl: string; oneClickUrl: string }> {
  const deadline = Date.now() + Math.max(digestPeriodMs * 4, 30_000);
  while (Date.now() < deadline) {
    const res = await fetch(at(mailboxUrl, "api/v1/messages?limit=50"));
    if (res.ok) {
      const { messages } = (await res.json()) as {
        messages?: {
          ID: string;
          Subject: string;
          To?: { Address: string }[];
        }[];
      };
      const hit = messages?.find(
        (m) =>
          m.To?.some(
            (to) => to.Address.toLowerCase() === recipientEmail.toLowerCase(),
          ) && /(?:waiting on you|updates?|nothing new) · /u.test(m.Subject),
      );
      if (hit) {
        const [msgRes, hdrRes] = await Promise.all([
          fetch(at(mailboxUrl, `api/v1/message/${hit.ID}`)),
          fetch(at(mailboxUrl, `api/v1/message/${hit.ID}/headers`)),
        ]);
        if (msgRes.ok && hdrRes.ok) {
          const msg = (await msgRes.json()) as { HTML?: string; Text?: string };
          const hdrs = (await hdrRes.json()) as Record<string, string[]>;
          const body = `${msg.HTML ?? ""}\n${msg.Text ?? ""}`.replaceAll(
            "&amp;",
            "&",
          );
          const footer =
            /https?:\/\/[^\s"'<>]+\/notifications\/unsubscribe\?token=[^&\s"'<>]+/u.exec(
              body,
            )?.[0];
          const unsub = Object.entries(hdrs).find(
            ([k]) => k.toLowerCase() === "list-unsubscribe",
          )?.[1][0];
          const oneClick = unsub
            ? /<(https?:\/\/[^>]+)>/u.exec(unsub)?.[1]
            : undefined;
          if (footer && oneClick)
            return { footerUrl: footer, oneClickUrl: oneClick };
        }
      }
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  throw new Error(`Timed out waiting for digest email to ${recipientEmail}`);
}

function forgeRequestToken(signedToken: string): string {
  const decoded = Buffer.from(signedToken, "base64url");
  const badTag = Buffer.from(decoded.subarray(-32));
  badTag[0] = (badTag[0] ?? 0) ^ 0xff;
  return Buffer.concat([
    decoded.subarray(0, 18),
    Buffer.from("waiting_on_you"),
    badTag,
  ]).toString("base64url");
}

test("web/catch-up/notifications: Open an unsubscribe link signed out, outside the shell", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const { api, web } = discovery.bases;
  if (!test.needs("surface.unsubscribe")) {
    const org = await target.makeOrg(1);
    if (
      !(await needsWithRefusals(
        { discovery, page, org },
        ...browserSignInNeeds,
      ))
    ) {
      return;
    }
    await test.step("signed out, an unreleased unsubscribe link goes through sign-in", async () => {
      const query = new URLSearchParams({ token: randomUUID() });
      await new SignInPage(page, web).expectRedirectFrom(
        at(web, `notifications/unsubscribe?${query}`),
      );
    });
    const { page: signedIn } = await signIn(org, personAt(org, 0));
    await test.step("an unreleased unsubscribe link shows a signed-in person the link notice", async () => {
      await new UnsubscribePage(signedIn, web).open(randomUUID());
      await expectLinkNotice(signedIn);
    });
    return;
  }

  const token = Buffer.concat([
    Buffer.from([1, 1]),
    Buffer.alloc(16),
    Buffer.from("digest"),
    Buffer.alloc(32),
  ]).toString("base64url");
  await test.step("a link that doesn't parse says so, signed out and outside the shell", async () => {
    const unsubscribe = new UnsubscribePage(page, web);
    await unsubscribe.open(randomUUID());
    await unsubscribe.expectInvalid();
    await new Shell(page, web).expectNone();
  });

  await test.step("opening without a token says the link doesn't work and offers no turn-off button", async () => {
    const unsubscribe = new UnsubscribePage(page, web);
    await unsubscribe.open();
    await unsubscribe.expectInvalid();
    await new Shell(page, web).expectNone();
  });

  await test.step("GET on the one-click address redirects to confirmation for the same token", async () => {
    const unsubscribe = new UnsubscribePage(page, web);
    await unsubscribe.openOneClick(
      at(web, `web/email-unsubscribes?${new URLSearchParams({ token })}`).href,
    );
    await unsubscribe.expectConfirm("digest");
    await new Shell(page, web).expectNone();
  });

  if (!test.needs("notifier_channels.email")) {
    await test.step("without email configured, one-click unsubscribe answers 503 and API answers 501", async () => {
      const status = await postOneClick(
        at(web, `web/email-unsubscribes?${new URLSearchParams({ token })}`),
      );
      expect(status).toBe(503);

      const apiUnsub = await fetch(at(api, "v1/me/notification-settings"), {
        method: "PATCH",
        credentials: "omit",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ unsubscribe_token: token }),
      });
      expect(apiUnsub.status).toBe(501);
      expect(await apiUnsub.json()).toMatchObject({
        code: "server.feature_unsupported",
      });
    });

    if (
      needsAll(
        ...browserSignInNeeds,
        ...cliSignInNeeds,
        "surface.notifications",
        "surface.web_api",
      )
    ) {
      const org = await target.makeOrg(1);
      const session = await signIn(org, personAt(org, 0));
      await test.step("without email configured, signed notification settings answer 501", async () => {
        const getRes = await asPerson(
          discovery,
          session,
          "v1/me/notification-settings",
        );
        await getRes.body?.cancel();
        expect(getRes.status).toBe(501);
      });
    }
    return;
  }

  const mailbox = target.mailbox;
  const digestPeriodMs = target.facts.timers["emails.advanced.digest_every"];
  if (!mailbox) throw new Error("email target requires target.mailbox");

  if (
    !needsAll(
      ...browserSignInNeeds,
      ...cliSignInNeeds,
      "surface.notifications",
      "surface.web_api",
    )
  ) {
    return;
  }

  const org = await target.makeOrg(1);
  const recipient = await signIn(org, personAt(org, 0));
  const profile = await readProfile(discovery, recipient);
  if (!profile.email) throw new Error("recipient profile requires an email");

  await patchSettings(discovery, recipient, {
    waiting_on_you: "on",
    digest: { frequency: "daily", skip_quiet_days: "off" },
  });
  const { footerUrl, oneClickUrl } = await pollDigestLinks(
    mailbox.url,
    profile.email,
    digestPeriodMs,
  );
  const footerToken = new URL(footerUrl).searchParams.get("token");
  if (!footerToken) throw new Error("footer unsubscribe link missed token");
  const unsubscribe = new UnsubscribePage(page, web);

  await test.step("a forged request-email token opens confirmation, refuses on submit, and changes no setting", async () => {
    const before = await readSettings(discovery, recipient);
    await unsubscribe.open(forgeRequestToken(footerToken));
    await unsubscribe.expectConfirm("waiting-on-you");
    await new Shell(page, web).expectNone();
    await unsubscribe.turnOff("waiting-on-you");
    await unsubscribe.expectInvalid();
    expect(await readSettings(discovery, recipient)).toEqual(before);
  });

  await test.step("opening and declining keep digest enabled", async () => {
    await unsubscribe.open(footerToken);
    await unsubscribe.expectConfirm("digest");
    await unsubscribe.keep("digest");
    await unsubscribe.expectKept();
    expect(await readSettings(discovery, recipient)).toMatchObject({
      waiting_on_you: "on",
      digest: { frequency: "daily" },
    });
  });

  await test.step("confirming turns off only Digest and repeats stay off", async () => {
    for (let attempt = 0; attempt < 2; attempt += 1) {
      await unsubscribe.open(footerToken);
      await unsubscribe.expectConfirm("digest");
      await unsubscribe.turnOff("digest");
      await unsubscribe.expectOff("digest");
      expect(await readSettings(discovery, recipient)).toMatchObject({
        waiting_on_you: "on",
        digest: { frequency: "off" },
      });
    }
  });

  await test.step("GET on the one-click address lands on confirmation for the same token and waits for confirmation", async () => {
    await patchSettings(discovery, recipient, {
      waiting_on_you: "on",
      digest: { frequency: "daily" },
    });
    const before = await readSettings(discovery, recipient);
    await unsubscribe.openOneClick(oneClickUrl);
    await unsubscribe.expectConfirm("digest");
    await new Shell(page, web).expectNone();
    expect(await readSettings(discovery, recipient)).toEqual(before);

    await unsubscribe.turnOff("digest");
    await unsubscribe.expectOff("digest");
    expect(await readSettings(discovery, recipient)).toMatchObject({
      waiting_on_you: "on",
      digest: { frequency: "off" },
    });
  });

  await test.step("one-click POST verifies missing, forged, and signed unsubscribe", async () => {
    await patchSettings(discovery, recipient, {
      digest: { frequency: "daily" },
    });
    expect(await postOneClick(at(web, "web/email-unsubscribes"))).toBe(400);
    expect(
      await postOneClick(
        at(web, `web/email-unsubscribes?${new URLSearchParams({ token })}`),
      ),
    ).toBe(404);
    expect(await readSettings(discovery, recipient)).toMatchObject({
      digest: { frequency: "daily" },
    });

    expect(await postOneClick(oneClickUrl)).toBe(204);
    expect(await readSettings(discovery, recipient)).toMatchObject({
      waiting_on_you: "on",
      digest: { frequency: "off" },
    });
  });
});
