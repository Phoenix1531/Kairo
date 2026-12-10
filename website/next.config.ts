import type { NextConfig } from "next";
import bundleAnalyzer from "@next/bundle-analyzer";

const withBundleAnalyzer = bundleAnalyzer({ enabled: process.env.ANALYZE === "true" });

const nextConfig: NextConfig = {
  // Static export: the site is served from ./out by Cloudflare Workers.
  output: "export",
  // No Node server exists to optimise images on demand, so the browser must
  // load the original files. Without this, Next emits `/_next/image?url=...`
  // URLs that 404 on a static host.
  images: {
    unoptimized: true,
  },
};

export default withBundleAnalyzer(nextConfig);
