import type { Metadata } from "next";
import { JetBrains_Mono } from "next/font/google";
import "./globals.css";
import { Nav } from "@/components/Nav";
import { Footer } from "@/components/Footer";

const mono = JetBrains_Mono({ variable: "--font-jetbrains", subsets: ["latin"], style: ["normal", "italic"] });

export const metadata: Metadata = {
  title: { default: "Kairo: the Linux power toolkit", template: "%s · Kairo" },
  description:
    "Type with your voice, draw over a live screen, find the gigabytes removed apps left behind: fourteen fast, local utilities for Ubuntu. Free.",
  openGraph: {
    title: "Kairo: the Linux power toolkit",
    description: "Voice typing, live screen drawing, an app manager that finds leftovers, and more. Fourteen local utilities for Ubuntu. Free.",
    type: "website",
  },
};

export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="en" className={mono.variable}>
      <body className="min-h-dvh overflow-x-hidden">
        <a href="#main" className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-50 focus:rounded focus:bg-ink focus:px-3 focus:py-2 focus:text-bg">
          Skip to content
        </a>
        <Nav />
        <main id="main">{children}</main>
        <Footer />
      </body>
    </html>
  );
}
