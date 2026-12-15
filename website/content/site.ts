// Everything that changes per release or per account, in one place.

import { version } from "./version";

// Re-exported so pages can import everything about the site from one place.
export { version };

/** The live site, used for canonical URLs and Open Graph tags. */
export const siteUrl = "https://kairo-website.arjun15310.workers.dev";

/** Switch `kind` to "store" (with the App Center URL) when Kairo is listed there. */
export const download: { kind: "deb" | "store"; url: string; label: string; size: string; file: string } = {
  kind: "deb",
  // The APT repo's pool keeps the last 3 versions, so this stays valid.
  url: `https://apt.getkairo.tech/pool/main/k/kairo/kairo_${version}_amd64.deb`,
  label: "download .deb",
  size: "34 MB",
  file: `kairo_${version}_amd64.deb`,
};

/** Where the "buy me a coffee" link points. */
export const coffeeUrl = "https://buymeacoffee.com/arjunkotha";

/**
 * Measured 2026-11-27 on Ubuntu 24.04, GNOME 46, i5-4210U, release build:
 * kairod VmRSS 8.1 MB (0.7 MB private), 0.0% CPU idle; .deb 32,278,960
 * bytes; Installed-Size 86,404 KiB. Voice models download separately.
 *
 * daemonMb is the figure shown on the site: the idle background service sits
 * at roughly 8 MB, presented as a round "~10 MB" so the claim stays a safe
 * upper bound. It is background RAM only, OCR and voice load their models
 * on top, and only while they run. Re-measure on release.
 */
export const footprint = {
  daemonMb: 10,
  idleCpu: 0,
  debMb: 32,
  installedMb: 86,
};

/** Stack Overflow Developer Survey 2025, personal use. */
export const distroShare = [
  { name: "Ubuntu", value: 27.8 },
  { name: "Debian", value: 11.4 },
  { name: "Arch", value: 9.7 },
  { name: "Fedora", value: 5.8 },
  { name: "NixOS", value: 3.4 },
  { name: "Pop!_OS", value: 2.3 },
];
export const surveyUrl = "https://survey.stackoverflow.co/2025/technology";

/** The source, for the star buttons. */
export const repoUrl = "https://github.com/Phoenix1531/Kairo";
