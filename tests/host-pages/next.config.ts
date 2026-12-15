import path from "node:path";
import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  output: "standalone",
  outputFileTracingRoot: path.join(import.meta.dirname, "../.."),
  transpilePackages: ["@lorebay/ui", "@lorebay/web"],
  agentRules: false,
  devIndicators: false,
  // Development Server Function logs would print private form state, such as the sign-up receipt.
  logging: { serverFunctions: false },
  turbopack: { resolveAlias: { "@host": "./src/host.ts" } },
};

export default nextConfig;
