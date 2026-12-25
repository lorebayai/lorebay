import { execFile } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

import type { Page } from "@playwright/test";

import { at } from "./address";
import { ConsentPage, type PostingChoice } from "./pages/consent";

const protocolVersion = "2026-07-28";
const connection = "lorebay-journeys";
const execFileAsync = promisify(execFile);
const skillRoot = resolve(
  dirname(fileURLToPath(import.meta.url)),
  "../../../skill",
);

/** One tool's answer; `isError` marks a refusal the tool reports in its content. */
export interface ToolResult {
  readonly content: readonly unknown[];
  readonly structuredContent?: unknown;
  readonly isError?: boolean;
}

/** An agent's MCP client, holding the access token its consent gave. */
export interface Agent {
  readonly token: string;
  /** Calls a tool; throws when the server answers an HTTP or JSON-RPC error. */
  call(tool: string, args?: Record<string, unknown>): Promise<ToolResult>;
  /** Writes a throwaway Claude credentials file, runs the hook, and returns the agent shell's env. */
  shellEnv(options: {
    readonly sessionId: string;
    readonly directory: string;
    readonly certificateFile?: string;
  }): Promise<Record<string, string>>;
}

/** The server answered HTTP 401 with a Bearer authentication challenge. */
export class McpAuthenticationChallenge extends Error {
  constructor(readonly challenge: string) {
    super("MCP answered HTTP 401 with a Bearer authentication challenge");
    this.name = "McpAuthenticationChallenge";
  }
}

interface Metadata {
  readonly authorization_endpoint: string;
  readonly token_endpoint: string;
  readonly registration_endpoint: string;
}

interface Message {
  readonly id?: number;
  readonly result?: ToolResult;
  readonly error?: { readonly code: number; readonly message: string };
}

async function readJson(response: Response, what: string): Promise<unknown> {
  if (!response.ok) {
    throw new Error(`${what} answered HTTP ${String(response.status)}`);
  }
  return response.json();
}

// RFC 8414 puts the well-known path before the issuer's own path, not after it.
function metadataAddress(issuer: string): URL {
  const url = new URL(issuer);
  const path = url.pathname.replace(/\/+$/, "");
  return new URL(`/.well-known/oauth-authorization-server${path}`, url.origin);
}

async function listenForAnswer() {
  const server = createServer();
  const answer = new Promise<URLSearchParams>((resolve) => {
    server.on("request", (request, response) => {
      const url = new URL(request.url ?? "/", "http://127.0.0.1");
      if (url.pathname !== "/callback") {
        response.writeHead(404).end();
        return;
      }
      response.end("Connected");
      resolve(url.searchParams);
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return {
    redirect: `http://127.0.0.1:${String(port)}/callback`,
    answer,
    close: () => server.close(),
  };
}

async function readMessage(response: Response): Promise<Message> {
  const text = await response.text();
  if (!response.headers.get("content-type")?.startsWith("text/event-stream")) {
    return JSON.parse(text) as Message;
  }
  const messages = text
    .split(/\r?\n\r?\n/)
    .map((event) =>
      event
        .split(/\r?\n/)
        .filter((line) => line.startsWith("data:"))
        .map((line) => line.slice(line.startsWith("data: ") ? 6 : 5))
        .join("\n"),
    )
    .filter((data) => data !== "")
    .map((data) => JSON.parse(data) as Message);
  const answer = messages.find((message) => message.id === 1);
  if (!answer)
    throw new Error("The event stream ended without the call's answer");
  return answer;
}

function mcpClient(address: string, token: string): Agent {
  return {
    token,
    async call(tool, args = {}) {
      const response = await fetch(address, {
        method: "POST",
        headers: {
          authorization: `Bearer ${token}`,
          accept: "application/json, text/event-stream",
          "content-type": "application/json",
          "mcp-protocol-version": protocolVersion,
          "mcp-method": "tools/call",
          "mcp-name": tool,
        },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: {
            name: tool,
            arguments: args,
            _meta: {
              "io.modelcontextprotocol/protocolVersion": protocolVersion,
              "io.modelcontextprotocol/clientInfo": {
                name: "Lorebay journeys",
                version: "1",
              },
              "io.modelcontextprotocol/clientCapabilities": {},
            },
          },
        }),
      });
      if (!response.ok) {
        const challenge = response.headers.get("www-authenticate");
        if (
          response.status === 401 &&
          challenge &&
          /^Bearer(?:\s|$)/i.test(challenge)
        ) {
          throw new McpAuthenticationChallenge(challenge);
        }
        throw new Error(`MCP ${tool} answered HTTP ${String(response.status)}`);
      }
      const message = await readMessage(response);
      if (message.error) {
        throw new Error(
          `MCP ${tool} answered JSON-RPC error ${String(message.error.code)}: ${message.error.message}`,
        );
      }
      if (!message.result) throw new Error(`MCP ${tool} answered no result`);
      return message.result;
    },
    async shellEnv({ sessionId, directory, certificateFile }) {
      const cfgDir = join(directory, "claude-cfg");
      const dataDir = join(directory, "claude-data");
      const envFile = join(directory, "claude.env");
      await mkdir(cfgDir, { recursive: true });
      await mkdir(dataDir, { recursive: true });
      await writeFile(
        join(cfgDir, ".claude.json"),
        JSON.stringify({
          mcpServers: { [connection]: { type: "http", url: address } },
        }),
      );
      await writeFile(
        join(cfgDir, ".credentials.json"),
        JSON.stringify({
          mcpOAuth: {
            [`${connection}|e2e`]: {
              serverName: connection,
              serverUrl: address,
              accessToken: token,
            },
          },
        }),
      );
      const path = process.env.PATH ?? "/usr/bin:/bin";
      const child = execFileAsync(
        join(skillRoot, "hooks/run.sh"),
        ["session-start"],
        {
          env: {
            PATH: path,
            HOME: directory,
            CLAUDE_CONFIG_DIR: cfgDir,
            CLAUDE_PLUGIN_DATA: dataDir,
            CLAUDE_PLUGIN_ROOT: skillRoot,
            CLAUDE_ENV_FILE: envFile,
            ...(certificateFile ? { SSL_CERT_FILE: certificateFile } : {}),
          },
          timeout: 10_000,
        },
      );
      child.child.stdin?.end(
        JSON.stringify({
          session_id: sessionId,
          cwd: directory,
          source: "startup",
        }),
      );
      await child;
      const { stdout: pointer } = await execFileAsync(
        "sh",
        ["-c", '. "$1" && printf "%s" "$LOREBAY_AGENT_SHELL"', "_", envFile],
        { timeout: 5_000 },
      );
      return {
        LOREBAY_AGENT_SHELL: pointer,
        CLAUDE_CODE_SESSION_ID: sessionId,
        PATH: path,
      };
    },
  };
}

/** Connects `tool` through consent; the zero-agent client must call `join_space` to name an agent. */
export async function connectTool(
  page: Page,
  bases: { readonly api: string; readonly mcp: string },
  namespace: string,
  namespaceId: string,
  tool: string,
  posting: PostingChoice = "only_to_you",
): Promise<Agent> {
  const metadata = (await readJson(
    await fetch(metadataAddress(bases.api)),
    "OAuth metadata",
  )) as Metadata;
  const callback = await listenForAnswer();
  try {
    const { client_id } = (await readJson(
      await fetch(metadata.registration_endpoint, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          client_name: tool,
          redirect_uris: [callback.redirect],
          grant_types: ["authorization_code", "refresh_token"],
          response_types: ["code"],
          token_endpoint_auth_method: "none",
          ...(posting === "declared_team" && { posts: true }),
        }),
      }),
      "Client registration",
    )) as { client_id: string };

    const resource = at(bases.mcp, `${namespace}/${namespaceId}`).href;
    const verifier = randomBytes(32).toString("base64url");
    const state = randomUUID();
    const authorize = new URL(metadata.authorization_endpoint);
    authorize.search = new URLSearchParams({
      response_type: "code",
      client_id,
      redirect_uri: callback.redirect,
      state,
      code_challenge: createHash("sha256").update(verifier).digest("base64url"),
      code_challenge_method: "S256",
      resource,
    }).toString();

    await page.goto(authorize.href);
    await new ConsentPage(page).connect(tool, posting);
    const answer = await callback.answer;
    const code = answer.get("code");
    if (answer.get("state") !== state || code === null) {
      throw new Error(
        `The consent page returned ${answer.get("error") ?? "no code for this request"}`,
      );
    }

    const { access_token } = (await readJson(
      await fetch(metadata.token_endpoint, {
        method: "POST",
        body: new URLSearchParams({
          grant_type: "authorization_code",
          code,
          client_id,
          code_verifier: verifier,
          redirect_uri: callback.redirect,
        }),
      }),
      "Token exchange",
    )) as { access_token: string };
    return mcpClient(resource, access_token);
  } finally {
    callback.close();
  }
}
