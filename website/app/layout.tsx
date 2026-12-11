import type { Metadata } from "next";
import { JetBrains_Mono } from "next/font/google";
import "./globals.css";
import { Nav } from "@/components/Nav";
import { Footer } from "@/components/Footer";
import { siteUrl } from "@/content/site";

const mono = JetBrains_Mono({ variable: "--font-jetbrains", subsets: ["latin"], style: ["normal", "italic"] });

const title = "Kairo – 14 Powerful Linux Desktop Productivity Tools";
const description =
  "Discover Kairo, an all-in-one Linux desktop toolkit with 14 productivity utilities. Get voice typing, clipboard management, quick launchers, screen tools, and more. Completely free and lightweight.";

export const metadata: Metadata = {
  metadataBase: new URL(siteUrl),
  title: { default: title, template: "%s · Kairo" },
  description,
  applicationName: "Kairo",
  keywords: [
    "Linux productivity tools",
    "Linux power tools",
    "Linux desktop utilities",
    "Linux developer tools",
    "Ubuntu productivity tools",
    "offline Linux tools",
    "lightweight Linux desktop utilities",
    "all-in-one Linux productivity toolkit",
  ],
  alternates: { canonical: "/" },
  openGraph: {
    title,
    description,
    url: siteUrl,
    siteName: "Kairo",
    type: "website",
  },
  twitter: {
    card: "summary",
    title,
    description,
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
