import { execFile, spawn } from "node:child_process";
import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { promisify } from "node:util";

/** A CLI failure, as `--json` prints it on standard error. */
export interface CliProblem {
  readonly code: string;
  readonly exit_code: number;
  readonly detail: string;
  /** The HTTP status from a server problem. */
  readonly status?: number;
  readonly errors?: readonly unknown[];
  readonly preview?: unknown;
  readonly confirmation?: string;
}

/** What one CLI command printed in plain mode, and how it exited. */
export interface PlainCliResult {
  readonly exitCode: number;
  readonly stdout: string;
  readonly stderr: string;
}

/** What one CLI command printed with `--json`, and how it exited. */
export interface CliResult {
  readonly exitCode: number;
  /** Each JSON object printed on standard output, in order. */
  readonly output: readonly unknown[];
  /** The failure printed on standard error; absent when it printed none, as a `waiting` or `partly_done` result does. */
  readonly problem?: CliProblem;
}

/** A running CLI command whose browser open was captured via `BROWSER`. */
export interface BrowserCliRun {
  /** The URL the CLI handed to `BROWSER`. */
  readonly url: string;
  /** Waits for the CLI to exit and returns its raw stdout/stderr. */
  wait(): Promise<PlainCliResult>;
  kill(): void;
}

/** The CLI under test, run with one person's home. */
export interface Cli {
  /** Runs `lorebay <args> --json`. */
  run(...args: string[]): Promise<CliResult>;
  /** Runs `lorebay <args>` without `--json`, returning raw stdout and stderr. */
  runPlain(...args: string[]): Promise<PlainCliResult>;
  /** Runs `lorebay <args>` with a stub `BROWSER` script that records the opened URL (Linux). */
  spawnWithBrowser(...args: string[]): Promise<BrowserCliRun>;
  /** The access token of the CLI's newest sign-in. */
  accessToken(): Promise<string>;
}

/** The executable, its home folder and the authority it trusts. */
export interface CliSetup {
  readonly executable: string;
  readonly home: string;
  readonly certificateFile?: string;
  readonly env?: Readonly<Record<string, string>>;
}

const run = promisify(execFile);
const codeLine = /Code ([0-9A-Z]+-[0-9A-Z]+)\./;

function environment({ home, certificateFile, env }: CliSetup) {
  return {
    ...env,
    LOREBAY_HOME: home,
    ...(certificateFile ? { SSL_CERT_FILE: certificateFile } : {}),
  };
}

function jsonLines(text: string): unknown[] {
  return text
    .split("\n")
    .filter((line) => line.trim() !== "")
    .map((line): unknown => JSON.parse(line));
}

function detail(text: string): string {
  return text.trim() ? `: ${text.trim()}` : "";
}

function isExit(
  error: unknown,
): error is { code: number; stdout: string; stderr: string } {
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    typeof error.code === "number"
  );
}

function readExit(
  exitCode: number,
  stdout: string,
  stderr: string,
): CliResult | undefined {
  try {
    const output = jsonLines(stdout);
    if (stderr.trim()) {
      return { exitCode, output, problem: JSON.parse(stderr) as CliProblem };
    }
    return output.length > 0 ? { exitCode, output } : undefined;
  } catch {
    return undefined;
  }
}

export function cliFor(setup: CliSetup): Cli {
  return {
    // The CLI prints no token, so this reads the file `lorebay login` writes.
    async accessToken() {
      const credentials = JSON.parse(
        await readFile(join(setup.home, "credentials.json"), "utf8"),
      ) as { readonly sign_ins: readonly { readonly access_token: string }[] };
      const newest = credentials.sign_ins.at(-1);
      if (!newest) throw new Error("The CLI holds no sign-in; run logIn first");
      return newest.access_token;
    },
    async run(...args) {
      try {
        const { stdout } = await run(setup.executable, [...args, "--json"], {
          env: environment(setup),
          timeout: 60_000,
          maxBuffer: 64 * 1024 * 1024,
        });
        return { exitCode: 0, output: jsonLines(stdout) };
      } catch (error) {
        if (!isExit(error)) throw error;
        const result = readExit(error.code, error.stdout, error.stderr);
        if (result) return result;
        const command = ["lorebay", ...args.slice(0, 1)].join(" ");
        throw new Error(
          `${command} exited ${String(error.code)} without JSON output${detail(error.stderr)}`,
        );
      }
    },
    async runPlain(...args) {
      try {
        const { stdout, stderr } = await run(setup.executable, args, {
          env: environment(setup),
          timeout: 60_000,
          maxBuffer: 64 * 1024 * 1024,
        });
        return { exitCode: 0, stdout, stderr };
      } catch (error) {
        if (!isExit(error)) throw error;
        return {
          exitCode: error.code,
          stdout: error.stdout,
          stderr: error.stderr,
        };
      }
    },
    async spawnWithBrowser(...args) {
      // On macOS webbrowser ignores BROWSER; headless Linux honors it.
      const dir = await mkdtemp(join(tmpdir(), "lorebay-browser-"));
      const opener = join(dir, "open.sh");
      const marker = join(dir, "url.txt");
      await writeFile(
        opener,
        `#!/bin/sh\nprintf '%s' "$1" > '${marker}'\nexit 0\n`,
      );
      await chmod(opener, 0o700);
      const child = spawn(setup.executable, args, {
        env: { ...environment(setup), BROWSER: opener },
        stdio: ["ignore", "pipe", "pipe"],
      });
      let stdout = "";
      let stderr = "";
      child.stdout.on("data", (chunk: Buffer) => {
        stdout += chunk.toString("utf8");
      });
      child.stderr.on("data", (chunk: Buffer) => {
        stderr += chunk.toString("utf8");
      });
      const closed = new Promise<number>((resolve, reject) => {
        child.once("error", reject);
        child.once("close", (code) => {
          resolve(code ?? 1);
        });
      });
      const cleanup = async () => {
        await rm(dir, { recursive: true, force: true });
      };
      const killChild = () => {
        if (child.exitCode === null && child.signalCode === null) {
          child.kill();
        }
      };
      const url = await new Promise<string>((resolve, reject) => {
        let done = false;
        const fail = (error: Error) => {
          if (done) return;
          done = true;
          clearInterval(timer);
          clearTimeout(deadline);
          killChild();
          void cleanup().finally(() => {
            reject(error);
          });
        };
        const timer = setInterval(() => {
          readFile(marker, "utf8").then(
            (text) => {
              if (text.trim() && !done) {
                done = true;
                clearInterval(timer);
                clearTimeout(deadline);
                resolve(text.trim());
              }
            },
            () => undefined,
          );
        }, 50);
        const deadline = setTimeout(() => {
          fail(new Error(`CLI did not open a browser URL: ${stderr}`));
        }, 30_000);
        void closed.then((code) => {
          clearTimeout(deadline);
          if (done) return;
          // A command can finish before the marker's next interval read.
          return readFile(marker, "utf8")
            .catch(() => undefined)
            .then((captured) => {
              if (done) return;
              if (captured?.trim()) {
                done = true;
                clearInterval(timer);
                resolve(captured.trim());
              } else {
                fail(
                  new Error(
                    `CLI exited ${String(code)} before opening a URL: ${stderr || stdout}`,
                  ),
                );
              }
            });
        }, fail);
      });
      return {
        url,
        async wait() {
          const exitCode = await closed;
          await cleanup();
          return { exitCode, stdout, stderr };
        },
        kill() {
          killChild();
          void cleanup();
        },
      };
    },
  };
}

/** Runs `lorebay login`, hands the code it prints to `confirm`, and waits for the CLI to sign in. */
export async function logIn(
  setup: CliSetup,
  server: string,
  confirm: (code: string) => Promise<void>,
): Promise<void> {
  const child = spawn(
    setup.executable,
    ["login", "--server", server, "--no-browser"],
    {
      env: environment(setup),
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 120_000,
    },
  );
  const errorLines: string[] = [];
  const closed = new Promise<{ ok: boolean; how: string }>(
    (resolve, reject) => {
      child.once("error", reject);
      child.once("close", (code, signal) => {
        resolve({
          ok: code === 0,
          how: signal ? `terminated by ${signal}` : `exited ${String(code)}`,
        });
      });
    },
  );
  try {
    const code = await new Promise<string>((resolve, reject) => {
      for (const stream of [child.stdout, child.stderr]) {
        createInterface({ input: stream }).on("line", (line) => {
          if (stream === child.stderr) errorLines.push(line);
          const match = codeLine.exec(line);
          if (match?.[1]) resolve(match[1]);
        });
      }
      void closed.then(({ how }) => {
        reject(
          new Error(
            `lorebay login ${how} before printing a code${detail(errorLines.join(" "))}`,
          ),
        );
      }, reject);
    });
    await confirm(code);
    const { ok, how } = await closed;
    if (!ok) {
      const said = errorLines.filter((line) => !line.includes(code));
      throw new Error(
        `lorebay login ${how} after its code was confirmed${detail(said.join(" "))}`,
      );
    }
  } finally {
    if (child.exitCode === null && child.signalCode === null) child.kill();
  }
}
