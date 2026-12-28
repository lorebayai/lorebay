import { generateKeyPairSync, randomUUID } from "node:crypto";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";

interface Account {
  readonly username: string;
  readonly password: string | null;
  readonly email?: string;
  readonly subject: string;
}

export async function startProvider() {
  const accounts = new Map<string, Account>();
  const { publicKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
  const jwk = {
    ...publicKey.export({ format: "jwk" }),
    kid: "journeys",
    use: "sig",
    alg: "ES256",
  };
  const server = createServer((request, response) => {
    const answer = (status: number, body: unknown) => {
      response.writeHead(status, { "content-type": "application/json" });
      response.end(JSON.stringify(body));
    };
    if (request.method === "GET" && request.url === "/jwks") {
      answer(200, { keys: [jwk] });
      return;
    }
    if (request.method !== "POST") {
      answer(404, {});
      return;
    }
    void (async () => {
      const chunks: Buffer[] = [];
      for await (const chunk of request)
        chunks.push(Buffer.from(chunk as Uint8Array));
      const body = JSON.parse(Buffer.concat(chunks).toString()) as Account;
      switch (request.url) {
        case "/accounts/create": {
          const account = { ...body, subject: randomUUID() };
          accounts.set(account.subject, account);
          answer(200, account);
          break;
        }
        case "/accounts/check":
          answer(
            200,
            [...accounts.values()].find(
              (account) =>
                (account.username === body.username ||
                  account.email === body.username) &&
                account.password === body.password,
            ) ?? { subject: null },
          );
          break;
        case "/accounts/delete":
          accounts.delete(body.subject);
          answer(200, {});
          break;
        default:
          answer(404, {});
      }
    })().catch(() => {
      answer(400, {});
    });
  });
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return {
    url: `http://127.0.0.1:${String((server.address() as AddressInfo).port)}`,
    stop: () =>
      new Promise<void>((resolve, reject) =>
        server.close((error) => {
          if (error) reject(error);
          else resolve();
        }),
      ),
  };
}
