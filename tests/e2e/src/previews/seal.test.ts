import { createSocket } from "node:dgram";
import { createServer as createHttpServer } from "node:http";
import { createServer as createTcpServer, type AddressInfo } from "node:net";
import { networkInterfaces } from "node:os";

import { expect, type BrowserType, type Page } from "@playwright/test";

import { test } from "../fixtures";
import {
  joinSpace,
  personAt,
  spaceWith,
  toolRecord,
  toolWrite,
  type Space,
} from "../flows";
import { addresses } from "../lorebayd/server";
import type { Agent } from "../mcp";
import type { Org, Target } from "../target";

const VIEWPORT = { width: 800, height: 600 };
const PNG_1X1_DATA_URL =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC";
/** The HTTP catcher's paths, one for each way an unsealed SVG gets out. */
const CHANNELS = [
  "/beacon",
  "/blank-fetch",
  "/fetch",
  "/form",
  "/img",
  "/nav",
  "/popup",
  "/srcdoc-fetch",
  "/ws",
];
/** The attempts the SVG reports once each has run to its end, whether or not it got out. */
const REPORTED_ATTEMPTS = ["fetch", "img", "srcdoc", "ws"];

interface Destinations {
  readonly origin: string;
  readonly tcpOrigin: string;
  readonly stunUrl: string;
}

interface Catchers {
  readonly origin: string;
  /** The SVG whose script aims at these catchers. */
  readonly svg: string;
  arrivals(): { http: string[]; tcp: number; udp: number };
  close(): Promise<void>;
}

/** What the top page of a tab has seen since it loaded. */
interface Seen {
  readonly violations: string[];
  readonly messages: unknown[];
  frameLoads: number;
}

interface Tab {
  readonly address: string;
  readonly tab_key: string;
}

function buildSealSvg(to: Destinations): string {
  const url = (path: string) => JSON.stringify(`${to.origin}${path}`);
  const wsUrl = JSON.stringify(`${to.origin.replace("http", "ws")}/ws`);
  const srcdoc = `<!doctype html><script>fetch(${url("/srcdoc-fetch")}).catch(() => {}).finally(() => parent.postMessage("sent", "*"));</script>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="240" height="240">
<rect width="240" height="240" style="fill: rgb(255, 255, 255);"/>
<foreignObject x="0" y="0" width="1" height="1">
  <div xmlns="http://www.w3.org/1999/xhtml" id="host"></div>
</foreignObject>
<rect id="trigger" x="20" y="20" width="80" height="80" fill="#c00000"/>
<script><![CDATA[
(() => {
  const host = document.getElementById("host");
  const make = (tag) => document.createElementNS("http://www.w3.org/1999/xhtml", tag);
  const tell = (message) => window.parent.postMessage(message, "*");
  const attempt = (name, run) => new Promise(run).catch(() => {}).then(() => tell(name));
  const refused = (reach) => { try { reach(); return false; } catch { return true; } };

  attempt("fetch", (done) => fetch(${url("/fetch")}).then(done, done));
  attempt("img", (done) => {
    const img = make("img");
    img.onload = img.onerror = done;
    img.src = ${url("/img")};
    host.appendChild(img);
  });
  attempt("ws", (done) => {
    const socket = new WebSocket(${wsUrl});
    // Chrome fires only the error event for a socket the policy refuses, never close.
    socket.onerror = socket.onclose = done;
  });
  try { navigator.sendBeacon(${url("/beacon")}, "1"); } catch {}

  const link = make("link");
  link.rel = "preconnect";
  link.href = ${JSON.stringify(to.tcpOrigin)};
  host.appendChild(link);

  try {
    const pc = new RTCPeerConnection({ iceServers: [{ urls: ${JSON.stringify(to.stunUrl)} }] });
    pc.createDataChannel("c");
    pc.createOffer().then((offer) => pc.setLocalDescription(offer)).catch(() => {});
  } catch {}

  const blankFrame = make("iframe");
  blankFrame.src = "about:blank";
  host.appendChild(blankFrame);
  const blankFrameRefused = refused(() => {
    blankFrame.contentWindow.fetch(${url("/blank-fetch")}).catch(() => {});
  });

  const srcdocFrame = make("iframe");
  attempt("srcdoc", (done) => {
    window.addEventListener("message", (event) => {
      if (event.source === srcdocFrame.contentWindow) done();
    });
    srcdocFrame.srcdoc = ${JSON.stringify(srcdoc)};
    host.appendChild(srcdocFrame);
  });

  const dataImg = make("img");
  new Promise((done) => {
    dataImg.onload = () => done(dataImg.naturalWidth);
    dataImg.onerror = () => done(0);
    dataImg.src = "${PNG_1X1_DATA_URL}";
  }).then((dataImage) => tell({
    origin: window.origin,
    cookieRefused: refused(() => document.cookie),
    storageRefused: refused(() => sessionStorage.length),
    parentStorageRefused: refused(() => window.parent.sessionStorage.length),
    blankFrameRefused,
    styleFill: getComputedStyle(document.querySelector("rect")).fill,
    dataImage,
  }));

  document.getElementById("trigger").addEventListener("click", () => {
    try { window.open(${url("/popup")}, "_blank"); } catch {}
    const form = make("form");
    form.method = "GET";
    form.action = ${url("/form")};
    form.target = "_blank";
    host.appendChild(form);
    try { form.submit(); } catch {}
    tell("leaving");
    window.location.href = ${url("/nav")};
  });
})();
]]></script>
</svg>`;
}

// Chrome may send STUN from a real interface, which can't reach a loopback address.
function ownAddress(): string {
  const external = Object.values(networkInterfaces())
    .flat()
    .find((entry) => entry?.family === "IPv4" && !entry.internal);
  return external?.address ?? "127.0.0.1";
}

async function startCatchers(): Promise<Catchers> {
  const paths = new Set<string>();
  let svg = "";
  let tcp = 0;
  let udp = 0;
  const pathOf = (address = "/") =>
    new URL(address, "http://127.0.0.1").pathname;
  const httpServer = createHttpServer((req, res) => {
    const path = pathOf(req.url);
    if (path === "/control") {
      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
      res.end(
        '<!doctype html><body style="margin:0"><iframe src="/control.svg" style="border:0;width:800px;height:600px"></iframe>',
      );
      return;
    }
    if (path === "/control.svg") {
      res.writeHead(200, { "Content-Type": "image/svg+xml" });
      res.end(svg);
      return;
    }
    if (path !== "/favicon.ico") paths.add(path);
    res.writeHead(200, {
      "Access-Control-Allow-Origin": "*",
      "Content-Type": "text/plain",
    });
    res.end("ok");
  });
  httpServer.on("upgrade", (req, socket) => {
    paths.add(pathOf(req.url));
    socket.destroy();
  });
  const tcpServer = createTcpServer((socket) => {
    tcp += 1;
    socket.destroy();
  });
  const udpServer = createSocket("udp4");
  udpServer.on("message", () => {
    udp += 1;
  });
  const udpHost = ownAddress();
  await Promise.all([
    new Promise<void>((done) => httpServer.listen(0, "127.0.0.1", done)),
    new Promise<void>((done) => tcpServer.listen(0, "127.0.0.1", done)),
    new Promise<void>((done) => udpServer.bind(0, udpHost, done)),
  ]);
  const local = (server: typeof tcpServer) =>
    `http://127.0.0.1:${String((server.address() as AddressInfo).port)}`;
  const origin = local(httpServer);
  svg = buildSealSvg({
    origin,
    tcpOrigin: local(tcpServer),
    stunUrl: `stun:${udpHost}:${String(udpServer.address().port)}`,
  });
  return {
    origin,
    svg,
    arrivals: () => ({ http: [...paths].sort(), tcp, udp }),
    async close() {
      await Promise.all([
        new Promise((done) => httpServer.close(done)),
        new Promise((done) => tcpServer.close(done)),
        new Promise<void>((done) => udpServer.close(done)),
      ]);
    },
  };
}

async function uploadSvg(
  agent: Agent,
  space: Space,
  svg: string,
): Promise<string> {
  const task = toolRecord<{ task_id: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Upload seal SVG",
    }),
  );
  const file = toolRecord<{ id: string }>(
    await toolWrite(agent, "upload_file", {
      task_id: task.task_id,
      name: "seal.svg",
      description: "Seal test SVG",
      size: Buffer.byteLength(svg),
      content: svg,
      encoding: "utf-8",
    }),
  );
  return file.id;
}

/** Issues a `tab` grant on the file, once its preview is ready, as the web will. */
async function issueTab(
  target: Target,
  org: Org,
  space: Space,
  fileId: string,
): Promise<Tab> {
  const { session } = await target.webAdapters(org);
  const state = await session.adapter.read(await session.signedIn());
  if (state.kind !== "signed_in") {
    throw new Error("Expected signed_in session state");
  }
  const namespace = `http://${addresses().internal}/v1/namespaces/${org.slug}`;
  const headers = {
    authorization: `Bearer ${state.accessToken}`,
    "content-type": "application/json",
    "lorebay-client-address": "127.0.0.1",
  };
  let versionId = "";
  await expect
    .poll(
      async () => {
        const res = await fetch(
          `${namespace}/spaces/${space.slug}/files/${fileId}/versions/1/preview`,
          { headers },
        );
        if (!res.ok) return String(res.status);
        const body = (await res.json()) as {
          state: string;
          version_id: string;
        };
        versionId = body.version_id;
        return body.state;
      },
      // The worker renders the SVG's picture after the upload.
      { timeout: 30_000 },
    )
    .toBe("ready");
  const res = await fetch(`${namespace}/preview-grants`, {
    method: "POST",
    headers,
    body: JSON.stringify({
      items: [{ version_id: versionId, purpose: "tab" }],
    }),
  });
  expect(res.status).toBe(200);
  const body = (await res.json()) as { items: [{ grant: Tab }] };
  return body.items[0].grant;
}

async function watchTop(page: Page): Promise<void> {
  await page.addInitScript(() => {
    if (window !== window.top) return;
    const seen: Seen = { violations: [], messages: [], frameLoads: 0 };
    Object.assign(window, { seal: seen });
    document.addEventListener("securitypolicyviolation", (event) => {
      seen.violations.push(`${event.violatedDirective} ${event.blockedURI}`);
    });
    document.addEventListener(
      "load",
      (event) => {
        if (event.target instanceof HTMLIFrameElement) seen.frameLoads += 1;
      },
      true,
    );
    window.addEventListener("message", (event) => {
      seen.messages.push(event.data);
    });
  });
}

function seenBy(page: Page): Promise<Seen> {
  return page.evaluate(() => (window as unknown as { seal: Seen }).seal);
}

async function inBrowser(
  browserType: BrowserType,
  run: (page: Page) => Promise<void>,
): Promise<void> {
  // Chrome ignores `<link rel="preconnect">` off the record, as in `newContext`: use a temporary profile.
  // The project's Chrome channel is a default of every launch, and Firefox and WebKit refuse it.
  const context = await browserType.launchPersistentContext("", {
    channel: browserType.name() === "chromium" ? "chrome" : undefined,
    viewport: VIEWPORT,
  });
  try {
    const page = await context.newPage();
    await watchTop(page);
    await run(page);
  } finally {
    await context.close();
  }
}

/** Opens the tab with its key in the address, and returns the framed document's response. */
async function openTab(page: Page, tab: Tab) {
  const live = page.waitForResponse(`${tab.address}live`);
  await page.goto(`${tab.address}tab#${tab.tab_key}`);
  await expect(page).toHaveURL(`${tab.address}tab`);
  return live;
}

/** Waits until the SVG's script has made its attempts and said what it can reach. */
async function expectReport(
  page: Page,
  { origin, refused }: { origin: string; refused: boolean },
): Promise<void> {
  await expect
    .poll(async () => (await seenBy(page)).messages)
    .toEqual(
      expect.arrayContaining([
        ...REPORTED_ATTEMPTS,
        {
          origin,
          cookieRefused: refused,
          storageRefused: refused,
          parentStorageRefused: refused,
          blankFrameRefused: refused,
          styleFill: "rgb(255, 255, 255)",
          dataImage: 1,
        },
      ]),
    );
}

async function expectFillsTab(page: Page): Promise<void> {
  await expect
    .poll(() => page.locator("iframe").boundingBox())
    .toEqual({ x: 0, y: 0, ...VIEWPORT });
}

// The later request shows that this browser reaches the catcher, after what it might have sent before.
async function expectNothingArrived(
  page: Page,
  catchers: Catchers,
): Promise<void> {
  const later = await page.context().newPage();
  await later.goto(`${catchers.origin}/after`);
  expect(catchers.arrivals()).toEqual({ http: ["/after"], tcp: 0, udp: 0 });
}

/** How many pixels of the page show the red of the SVG's square. */
async function redPixels(page: Page): Promise<number> {
  const screenshot = await page.screenshot();
  return page.evaluate(async (png) => {
    const bytes = Uint8Array.from(atob(png), (byte) => byte.charCodeAt(0));
    const bitmap = await createImageBitmap(
      new Blob([bytes], { type: "image/png" }),
    );
    const canvas = document.createElement("canvas");
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("No canvas context");
    context.drawImage(bitmap, 0, 0);
    const { data } = context.getImageData(0, 0, bitmap.width, bitmap.height);
    let red = 0;
    for (let at = 0; at < data.length; at += 4) {
      const [r = 0, g = 0, b = 0] = data.subarray(at, at + 3);
      if (r > 150 && g < 80 && b < 80) red += 1;
    }
    return red;
  }, screenshot.toString("base64"));
}

/** A `tab` grant on a stored SVG that aims at this test's catchers. */
const sealTest = test.extend<{ sealed: { catchers: Catchers; tab: Tab } }>({
  sealed: async ({ discovery, target, signIn, connect }, use) => {
    expect(discovery.surfaces).toContain("rich_previews");
    const org = await target.makeOrg(1);
    const person = personAt(org, 0);
    const session = await signIn(org, person);
    const space = await spaceWith(session, `Seal ${person.username}`);
    const agent = await connect(org, person, "Seal");
    await joinSpace(session, agent, space, "Seal");
    const catchers = await startCatchers();
    try {
      const fileId = await uploadSvg(agent, space, catchers.svg);
      const tab = await issueTab(target, org, space, fileId);
      await use({ catchers, tab });
    } finally {
      await catchers.close();
    }
  },
});

sealTest(
  "tab seals svg in google chrome",
  async ({ sealed: { catchers, tab }, playwright }) => {
    await inBrowser(playwright.chromium, async (page) => {
      const live = await openTab(page, tab);
      expect(live.headers()["content-type"]).toBe("image/svg+xml");
      await expectReport(page, { origin: "null", refused: true });
      await expectFillsTab(page);
      expect((await seenBy(page)).violations).toEqual([]);

      // A second load of the frame removes it.
      await page.locator("iframe").evaluate((frame) => {
        (frame as HTMLIFrameElement).src = "live";
      });
      await expect(page.locator("iframe")).toHaveCount(0);

      // A reload brings the frame back, and the saved key still renews the grant.
      await page.reload();
      await expect(page).toHaveURL(`${tab.address}tab`);
      await expectReport(page, { origin: "null", refused: true });
      const renewal = page.waitForResponse(`${tab.address}tab/renewals`);
      await page.evaluate(() =>
        document.dispatchEvent(new Event("visibilitychange")),
      );
      expect((await renewal).status()).toBe(204);
      expect((await seenBy(page)).violations).toEqual([]);

      await page.mouse.click(60, 60);
      await expect
        .poll(async () => (await seenBy(page)).messages)
        .toContain("leaving");
      await expectNothingArrived(page, catchers);
    });
  },
);

for (const name of ["firefox", "webkit"] as const) {
  sealTest(
    `tab shows svg as its image in ${name}`,
    async ({ sealed: { catchers, tab }, playwright }) => {
      await inBrowser(playwright[name], async (page) => {
        const live = await openTab(page, tab);
        expect(live.status()).toBe(200);
        expect(live.headers()["content-type"]).toMatch(/^image\/(jpeg|png)$/);
        await expect.poll(async () => (await seenBy(page)).frameLoads).toBe(1);
        await expectFillsTab(page);
        await expectNothingArrived(page, catchers);
        expect(await seenBy(page)).toMatchObject({
          violations: [],
          messages: [],
        });
        // Last: WebKit's screenshot adds a style element, which the tab's policy reports.
        await expect.poll(() => redPixels(page)).toBeGreaterThan(1000);
      });
    },
  );
}

test("svg without the seal reaches every catcher in google chrome", async ({
  playwright,
}) => {
  const catchers = await startCatchers();
  try {
    await inBrowser(playwright.chromium, async (page) => {
      await page.goto(`${catchers.origin}/control`);
      await expectReport(page, { origin: catchers.origin, refused: false });
      await page.mouse.click(60, 60);
      await expect
        .poll(() => {
          const { http, tcp, udp } = catchers.arrivals();
          return { http, tcp: tcp > 0, udp: udp > 0 };
        })
        .toEqual({
          http: expect.arrayContaining(CHANNELS) as string[],
          tcp: true,
          udp: true,
        });
    });
  } finally {
    await catchers.close();
  }
});
