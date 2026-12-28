import { randomBytes } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  addresses,
  builds,
  daemonReady,
  start,
  stop,
  timerGroups,
  waitForStartup,
  webEnvironment,
  webReady,
} from "../lorebayd/server";

export async function startReferenceHost(folder: string, provider: string) {
  const at = addresses();
  const env = Object.fromEntries(
    Object.entries(process.env).filter(
      ([name]) => !/^(lorebay_ref__|web__)/i.test(name),
    ),
  );
  const config = join(folder, "reference-host.json");
  await mkdir(join(folder, "data"));
  await writeFile(
    config,
    JSON.stringify({
      database_url:
        process.env.DATABASE_URL || `sqlite:${join(folder, "lorebay.sqlite3")}`,
      data_directory: join(folder, "data"),
      listen_address: at.listen,
      internal_listen_address: at.internal,
      render_listen_address: at.render,
      web_process_url: `http://${at.webProcess}`,
      bases: { web: at.web },
      org: { bootstrap: false },
      identity: {
        hash_key: randomBytes(32).toString("hex"),
        sign_up: "open",
        issuers: [
          {
            issuer: provider,
            jwks_uri: `${provider}/jwks`,
            audience: "journeys",
          },
        ],
      },
      telemetry: { log_format: "json" },
      ...timerGroups(),
    }),
    { mode: 0o600 },
  );
  const children: Parameters<typeof start>[0] = [];
  const close = async () => {
    await Promise.all(children.map(stop));
  };
  try {
    const host = start(
      children,
      "reference-host",
      fileURLToPath(
        new URL(
          "../../../../target/debug/examples/reference_host",
          import.meta.url,
        ),
      ),
      ["--config", config, "serve"],
      env,
      folder,
    );
    const closing = new AbortController().signal;
    await waitForStartup(
      host,
      `${at.web}/readyz`,
      (log) => daemonReady(log, at),
      (status) => status === 200,
      closing,
    );
    const web = start(
      children,
      "web",
      process.execPath,
      [join(builds().app, ".next", "standalone", "apps", "app", "server.js")],
      {
        ...env,
        NODE_ENV: "production",
        NEXT_TELEMETRY_DISABLED: "1",
        HOSTNAME: "127.0.0.1",
        PORT: String(at.ports[3]),
        ...webEnvironment(at),
        NEXT_SERVER_ACTIONS_ENCRYPTION_KEY: randomBytes(32).toString("base64"),
      },
      folder,
    );
    await waitForStartup(
      web,
      `http://${at.webProcess}/`,
      webReady,
      (status) => status < 500,
      closing,
      host,
    );
    return close;
  } catch (error) {
    await close();
    throw error;
  }
}
