import { connect, createServer, type AddressInfo, type Socket } from "node:net";

/** A SOCKS5 relay for one browser context, whose connections a journey cuts as a lost network would. */
export async function openRelay() {
  const sockets = new Set<Socket>();
  let down = false;
  let severing: { start: string; done: () => void } | undefined;

  function track(socket: Socket) {
    sockets.add(socket);
    socket.on("error", () => socket.destroy());
    socket.on("close", () => sockets.delete(socket));
  }

  const server = createServer((client) => {
    if (down) {
      client.destroy();
      return;
    }
    track(client);
    client.once("data", () => {
      client.write(Buffer.from([5, 0]));
      client.once("data", (request: Buffer) => {
        const host =
          request[3] === 3
            ? request.toString("latin1", 5, request.length - 2)
            : [...request.subarray(4, 8)].join(".");
        const upstream = connect(
          request.readUInt16BE(request.length - 2),
          host,
          () => {
            client.write(Buffer.from([5, 0, 0, 1, 0, 0, 0, 0, 0, 0]));
            let sever: (() => void) | undefined;
            client.on("data", (bytes: Buffer) => {
              const sent = bytes.toString("latin1");
              if (
                severing &&
                sent.startsWith(severing.start) &&
                sent.includes("_rsc=") &&
                !sent.includes("next-router-prefetch")
              ) {
                sever = severing.done;
                severing = undefined;
              }
            });
            client.pipe(upstream);
            upstream.on("data", (answer: Buffer) => {
              if (!sever) {
                client.write(answer);
                return;
              }
              upstream.destroy();
              // The headers and one byte, so that the answer has begun when it is cut.
              const begun = answer.indexOf("\r\n\r\n") + 5;
              client.write(answer.subarray(0, begun), sever);
            });
          },
        );
        track(upstream);
        upstream.on("close", () => client.end());
        client.on("close", () => upstream.destroy());
      });
    });
  });
  await new Promise<void>((resolve) => {
    server.listen(0, "127.0.0.1", resolve);
  });
  const { port } = server.address() as AddressInfo;

  function cut() {
    down = true;
    for (const socket of sockets) socket.destroy();
  }

  return {
    // Chromium reaches loopback directly unless the bypass list says otherwise.
    proxy: {
      server: `socks5://127.0.0.1:${String(port)}`,
      bypass: "<-loopback>",
    },
    cut,
    /** Cuts partway through the server's answer to the next read of the page at `path`. */
    cutNextRead(path: string) {
      return new Promise<void>((resolve) => {
        const done = () => {
          cut();
          resolve();
        };
        severing = { start: `GET ${path}?`, done };
      });
    },
    restore() {
      down = false;
    },
    close() {
      cut();
      server.close();
    },
  };
}
