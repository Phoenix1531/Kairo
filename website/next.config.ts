import type { NextConfig } from "next";
import bundleAnalyzer from "@next/bundle-analyzer";

const nextConfig: NextConfig = {
  output: "export",
  // Analyze bundle sizes: ANALYZE=true pnpm build
  ...(process.env.ANALYZE === "true" && {
    webpack(config, { isServer }) {
      // Add module kind analysis
      return config;
    },
  }),
  images: {
    unoptimized: true,
  },
};

export default nextConfig;
