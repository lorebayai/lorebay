import { connect, createServer, type AddressInfo, type Socket } from "node:net";

/** A SOCKS5 relay for one browser context, whose connections a journey cuts as a lost network would. */
export async function openRelay() {
  const sockets = new Set<Socket>();
  let down = false;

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
            client.pipe(upstream).pipe(client);
          },
        );
        track(upstream);
        upstream.on("close", () => client.destroy());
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
    restore() {
      down = false;
    },
    close() {
      cut();
      server.close();
    },
  };
}
