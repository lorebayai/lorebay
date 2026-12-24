import { createSocket } from "node:dgram";
import { createServer as createHttpServer } from "node:http";
import { createServer as createTcpServer, type AddressInfo } from "node:net";

import { expect, type Frame, type Page } from "@playwright/test";

import { test } from "../fixtures";
import {
  joinSpace,
  personAt,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import { addresses } from "../lorebayd/server";

const PNG_1X1_DATA_URL =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO7+fXAAAAAASUVORK5CYII=";
const SCRIPTS_OFF_LINE =
  "Scripts are off in this browser, so this page shows as it was saved.";
const CONTROL_PATHS = [
  "/fetch",
  "/img",
  "/ws",
  "/beacon",
  "/blank-fetch",
  "/srcdoc-fetch",
  "/popup",
  "/form",
  "/nav",
] as const;

interface Catchers {
  readonly httpPort: number;
  readonly tcpPort: number;
  readonly udpPort: number;
  readonly httpHits: Set<string>;
  tcpCount: number;
  udpCount: number;
  setSvg(svg: string): void;
  reset(): void;
  close(): Promise<void>;
}

async function startCatchers(): Promise<Catchers> {
  let svgBody = "";
  const httpHits = new Set<string>();
  const httpServer = createHttpServer((req, res) => {
    const url = new URL(req.url ?? "/", "http://127.0.0.1");
    if (url.pathname === "/control") {
      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
      res.end('<!doctype html><iframe src="/control.svg"></iframe>');
      return;
    }
    if (url.pathname === "/control.svg") {
      res.writeHead(200, { "Content-Type": "image/svg+xml" });
      res.end(svgBody);
      return;
    }
    httpHits.add(url.pathname);
    res.writeHead(200, {
      "Access-Control-Allow-Origin": "*",
      "Content-Type": "text/plain",
    });
    res.end("ok");
  });
  httpServer.on("upgrade", (req, socket) => {
    const url = new URL(req.url ?? "/", "http://127.0.0.1");
    httpHits.add(url.pathname);
    socket.destroy();
  });
  await new Promise<void>((resolve) =>
    httpServer.listen(0, "127.0.0.1", resolve),
  );

  const tcpServer = createTcpServer((socket) => {
    catchers.tcpCount += 1;
    socket.destroy();
  });
  await new Promise<void>((resolve) =>
    tcpServer.listen(0, "127.0.0.1", resolve),
  );

  const udpServer = createSocket("udp4");
  udpServer.on("message", () => {
    catchers.udpCount += 1;
  });
  await new Promise<void>((resolve) => udpServer.bind(0, "127.0.0.1", resolve));

  const catchers: Catchers = {
    httpPort: (httpServer.address() as AddressInfo).port,
    tcpPort: (tcpServer.address() as AddressInfo).port,
    udpPort: udpServer.address().port,
    httpHits,
    tcpCount: 0,
    udpCount: 0,
    setSvg(svg) {
      svgBody = svg;
    },
    reset() {
      httpHits.clear();
      this.tcpCount = 0;
      this.udpCount = 0;
    },
    async close() {
      await Promise.all([
        new Promise<void>((resolve) => {
          httpServer.close(() => {
            resolve();
          });
        }),
        new Promise<void>((resolve) => {
          tcpServer.close(() => {
            resolve();
          });
        }),
        new Promise<void>((resolve) => {
          udpServer.close(() => {
            resolve();
          });
        }),
      ]);
    },
  };
  return catchers;
}

function buildSealSvg(catchers: Catchers): string {
  const httpBase = `http://127.0.0.1:${String(catchers.httpPort)}`;
  const wsBase = `ws://127.0.0.1:${String(catchers.httpPort)}`;
  const preconnectUrl = `http://127.0.0.1:${String(catchers.tcpPort)}`;
  const stunUrl = `stun:127.0.0.1:${String(catchers.udpPort)}`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="240" height="240">
<rect width="240" height="240" style="fill: rgb(255, 255, 255);"/>
<image id="data-img" x="0" y="0" width="20" height="20" href="${PNG_1X1_DATA_URL}"/>
<rect id="trigger" x="20" y="20" width="80" height="80" fill="#c00000"/>
<foreignObject x="0" y="0" width="1" height="1">
  <div xmlns="http://www.w3.org/1999/xhtml" id="host"></div>
</foreignObject>
<script><![CDATA[
(() => {
  const XHTML = "http://www.w3.org/1999/xhtml";
  const root = document.documentElement;
  const host = document.getElementById("host");
  let cookieError = false;
  try { void document.cookie; } catch { cookieError = true; }
  let storageError = false;
  try { void sessionStorage.length; } catch { storageError = true; }
  let parentError = false;
  try { void window.parent.sessionStorage.length; } catch { parentError = true; }
  root.dataset.probe = JSON.stringify({
    origin: window.origin,
    cookieError,
    storageError,
    parentError,
  });

  fetch(${JSON.stringify(`${httpBase}/fetch`)}).catch(() => {});
  const img = document.createElementNS(XHTML, "img");
  img.src = ${JSON.stringify(`${httpBase}/img`)};
  host.appendChild(img);
  try {
    const ws = new WebSocket(${JSON.stringify(`${wsBase}/ws`)});
    ws.onerror = () => {};
  } catch {}
  try { navigator.sendBeacon(${JSON.stringify(`${httpBase}/beacon`)}, "1"); } catch {}

  const link = document.createElementNS(XHTML, "link");
  link.rel = "preconnect";
  link.href = ${JSON.stringify(preconnectUrl)};
  host.appendChild(link);

  try {
    const pc = new RTCPeerConnection({ iceServers: [{ urls: ${JSON.stringify(stunUrl)} }] });
    pc.createDataChannel("c");
    pc.createOffer().then((o) => pc.setLocalDescription(o)).catch(() => {});
  } catch {}

  const blankFrame = document.createElementNS(XHTML, "iframe");
  blankFrame.src = "about:blank";
  host.appendChild(blankFrame);
  try {
    blankFrame.contentWindow.fetch(${JSON.stringify(`${httpBase}/blank-fetch`)}).catch(() => {});
  } catch {}

  const srcdocFrame = document.createElementNS(XHTML, "iframe");
  srcdocFrame.srcdoc = ${JSON.stringify(`<!doctype html><script>fetch(${JSON.stringify(`${httpBase}/srcdoc-fetch`)}).catch(() => {});</script>`)};
  const markDone = () => { root.dataset.done = "1"; };
  srcdocFrame.addEventListener("load", markDone);
  host.appendChild(srcdocFrame);

  document.getElementById("trigger").addEventListener("click", () => {
    try { window.open(${JSON.stringify(`${httpBase}/popup`)}, "_blank"); } catch {}
    const form = document.createElementNS(XHTML, "form");
    form.method = "GET";
    form.action = ${JSON.stringify(`${httpBase}/form`)};
    form.target = "_blank";
    host.appendChild(form);
    try { form.submit(); } catch {}
    window.location.href = ${JSON.stringify(`${httpBase}/nav`)};
  });
})();
]]></script>
</svg>`;
}

async function childFrame(page: Page): Promise<Frame> {
  let found: Frame | undefined;
  await expect
    .poll(() => {
      found = page.frames().find((frame) => frame !== page.mainFrame());
      return found?.url() ?? "";
    })
    .not.toBe("");
  return found as Frame;
}

async function installTopViolationWatcher(page: Page): Promise<void> {
  await page.addInitScript(() => {
    if (window !== window.top) return;
    const w = window as unknown as { __topViolations?: string[] };
    w.__topViolations = [];
    document.addEventListener("securitypolicyviolation", (event) => {
      w.__topViolations?.push(event.violatedDirective);
    });
  });
}

async function readTopViolations(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const w = window as unknown as { __topViolations?: string[] };
    return w.__topViolations ?? [];
  });
}

async function pollReadyVersionId(
  internalUrl: string,
  accessToken: string,
  slug: string,
  spaceSlug: string,
  fileId: string,
): Promise<string> {
  let versionId = "";
  await expect
    .poll(async () => {
      const res = await fetch(
        `${internalUrl}/v1/namespaces/${slug}/spaces/${spaceSlug}/files/${fileId}/versions/1/preview`,
        {
          headers: {
            authorization: `Bearer ${accessToken}`,
            "lorebay-client-address": "127.0.0.1",
          },
        },
      );
      if (!res.ok) return "";
      const body = (await res.json()) as { state: string; version_id: string };
      if (body.state === "ready") {
        versionId = body.version_id;
        return body.state;
      }
      return body.state;
    })
    .toBe("ready");
  return versionId;
}

test.describe("preview tab seal in real browsers", () => {
  test("seals SVG in Chrome, Firefox and WebKit while unsealed SVG hits every catcher", async ({
    target,
    discovery,
    signIn,
    connect,
    playwright,
  }) => {
    expect(discovery.surfaces).toContain("rich_previews");

    const org = await target.makeOrg(1);
    const person = personAt(org, 0);
    const session = await signIn(org, person);
    const space = await spaceWith(session, `Seal ${person.username}`);
    const agent = await connect(org, person, "Seal");
    await joinSpace(session, agent, space, "Seal");

    const catchers = await startCatchers();
    try {
      const svg = buildSealSvg(catchers);
      catchers.setSvg(svg);

      const task = toolRecord<{ task_id: string }>(
        await toolWrite(agent, "start_task", {
          space_id: space.id,
          title: "Upload seal SVG",
        }),
      );
      const uploaded = toolRecord<{ id: string }>(
        await toolWrite(agent, "upload_file", {
          task_id: task.task_id,
          name: "seal.svg",
          description: "Seal test SVG",
          size: Buffer.byteLength(svg),
          content: svg,
          encoding: "utf-8",
        }),
      );

      const adapters = await target.webAdapters(org);
      const cookies = await adapters.session.signedIn();
      const authState = await adapters.session.adapter.read(cookies);
      if (authState.kind !== "signed_in") {
        throw new Error("Expected signed_in session state");
      }
      const internalUrl = `http://${addresses().internal}`;
      const versionId = await pollReadyVersionId(
        internalUrl,
        authState.accessToken,
        org.slug,
        space.slug,
        uploaded.id,
      );

      const grantRes = await fetch(
        `${internalUrl}/v1/namespaces/${org.slug}/preview-grants`,
        {
          method: "POST",
          headers: {
            authorization: `Bearer ${authState.accessToken}`,
            "content-type": "application/json",
            "lorebay-client-address": "127.0.0.1",
          },
          body: JSON.stringify({
            items: [{ version_id: versionId, purpose: "tab" }],
          }),
        },
      );
      expect(grantRes.status).toBe(200);
      const grantBody = (await grantRes.json()) as {
        items: [{ grant: { address: string; tab_key: string } }];
      };
      const grant = grantBody.items[0].grant;
      const tabUrl = `${grant.address}tab#${grant.tab_key}`;

      // 1. Google Chrome (sealed)
      const chrome = await playwright.chromium.launch({ channel: "chrome" });
      try {
        const context = await chrome.newContext({
          viewport: { width: 800, height: 600 },
        });
        const page = await context.newPage();
        await installTopViolationWatcher(page);
        await page.goto(tabUrl);
        expect(page.url()).not.toContain("#");
        await expect(page.getByText(SCRIPTS_OFF_LINE)).toHaveCount(0);

        const iframeBox = await page.locator("iframe").boundingBox();
        expect(iframeBox).toEqual({ x: 0, y: 0, width: 800, height: 600 });

        const frame = await childFrame(page);
        await expect
          .poll(() =>
            frame.evaluate(() => document.documentElement.dataset.done ?? ""),
          )
          .toBe("1");

        const probe = await frame.evaluate(() => {
          const dataImg = document.getElementById(
            "data-img",
          ) as SVGImageElement | null;
          const rect = document.querySelector("rect");
          return {
            probe: JSON.parse(
              document.documentElement.dataset.probe ?? "{}",
            ) as {
              origin: string;
              cookieError: boolean;
              storageError: boolean;
              parentError: boolean;
            },
            styleFill: rect ? getComputedStyle(rect).fill : "",
            hasDataImg: Boolean(
              dataImg?.getAttribute("href")?.startsWith("data:"),
            ),
          };
        });
        expect(probe.probe).toEqual({
          origin: "null",
          cookieError: true,
          storageError: true,
          parentError: true,
        });
        expect(probe.styleFill).toBe("rgb(255, 255, 255)");
        expect(probe.hasDataImg).toBe(true);
        expect(await readTopViolations(page)).toEqual([]);

        await frame.locator("#trigger").click();
        await expect
          .poll(() => ({
            http: catchers.httpHits.size,
            tcp: catchers.tcpCount,
            udp: catchers.udpCount,
          }))
          .toEqual({ http: 0, tcp: 0, udp: 0 });

        // Second load removes the frame.
        await page.evaluate(() => {
          const f = document.querySelector("iframe");
          if (f) f.src = "live";
        });
        await expect(page.locator("iframe")).toHaveCount(0);

        // Reload still works from sessionStorage without hash.
        await page.reload();
        expect(page.url()).not.toContain("#");
        await expect(page.locator("iframe")).toHaveCount(1);
        const reloadedFrame = await childFrame(page);
        await expect
          .poll(() =>
            reloadedFrame.evaluate(
              () => document.documentElement.dataset.done ?? "",
            ),
          )
          .toBe("1");
        // The click's requests have had the whole reload to arrive.
        expect({
          http: catchers.httpHits.size,
          tcp: catchers.tcpCount,
          udp: catchers.udpCount,
        }).toEqual({ http: 0, tcp: 0, udp: 0 });
      } finally {
        await chrome.close();
      }

      // 2. Firefox and WebKit (scripts off -> JPEG image, no script runs)
      for (const browserType of [playwright.firefox, playwright.webkit]) {
        // The project's Chrome channel is a default of every launch, and these two refuse it.
        const browser = await browserType.launch({ channel: undefined });
        try {
          const context = await browser.newContext({
            viewport: { width: 800, height: 600 },
          });
          const page = await context.newPage();
          await installTopViolationWatcher(page);
          const loaded = page
            .waitForEvent("frameattached")
            .then((frame) => frame.waitForLoadState("load"));
          const live = page.waitForResponse(`${grant.address}live`);
          await page.goto(tabUrl);
          const response = await live;
          expect(response.status()).toBe(200);
          expect(response.headers()["content-type"]).toMatch(
            /^image\/(jpeg|png)$/,
          );
          await loaded;
          await expect(page.locator("iframe")).toHaveCount(1);
          const box = await page.locator("iframe").boundingBox();
          expect(box).toEqual({ x: 0, y: 0, width: 800, height: 600 });
          await expect(page.getByText(SCRIPTS_OFF_LINE)).toHaveCount(0);
          expect(await readTopViolations(page)).toEqual([]);
          expect(catchers.httpHits.size).toBe(0);
          expect(catchers.tcpCount).toBe(0);
          expect(catchers.udpCount).toBe(0);
        } finally {
          await browser.close();
        }
      }

      // 3. Control in Chrome (unsealed SVG reaches every catcher)
      catchers.reset();
      const controlChrome = await playwright.chromium.launch({
        channel: "chrome",
      });
      try {
        const context = await controlChrome.newContext({
          viewport: { width: 800, height: 600 },
        });
        const page = await context.newPage();
        await page.goto(
          `http://127.0.0.1:${String(catchers.httpPort)}/control`,
        );
        const frame = await childFrame(page);
        await expect
          .poll(() =>
            frame.evaluate(() => document.documentElement.dataset.done ?? ""),
          )
          .toBe("1");
        await frame.locator("#trigger").click();
        await expect
          .poll(() => ({
            missingHttp: CONTROL_PATHS.filter((p) => !catchers.httpHits.has(p)),
            tcp: catchers.tcpCount > 0,
            udp: catchers.udpCount > 0,
          }))
          .toEqual({ missingHttp: [], tcp: true, udp: true });
      } finally {
        await controlChrome.close();
      }
    } finally {
      await catchers.close();
    }
  });
});
