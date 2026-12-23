import path from "node:path";
import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  output: "standalone",
  outputFileTracingRoot: path.join(import.meta.dirname, "../.."),
  transpilePackages: ["@lorebay/ui", "@lorebay/web"],
  agentRules: false,
  allowedDevOrigins: ["lorebay.example.com"],
  devIndicators: false,
  // The proxy drops `Next-Url` for a page's own address; with this check on, Next redirects those requests in a loop.
  experimental: { validateRSCRequestHeaders: false },
  rewrites: () => ({
    beforeFiles: ["app", "sample-team"].map((prefix) => ({
      source: `/${prefix}/:path*`,
      destination: "/:path*",
      has: [{ type: "header" as const, key: "x-fixture-prefix", value: "1" }],
    })),
  }),
  // Development Server Function logs would print private form state, such as the sign-up receipt.
  logging: { serverFunctions: false },
  turbopack: {
    resolveAlias: {
      "@host": "./src/host.ts",
      "next-intl/config": "@lorebay/web/next/request-config",
    },
  },
};

export default nextConfig;
