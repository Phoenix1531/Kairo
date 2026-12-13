"use client";

import { useState } from "react";

/** A terminal line with a copy button. */
export function CopyCommand({ command, caret = false }: { command: string; caret?: boolean }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(command);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {}
  };
  return (
    <div className="flex items-center gap-3 rounded-xl border border-line bg-card px-4 py-3 font-mono text-[13px]">
      <span className="select-none text-teal">$</span>
      <code className={`scroll-x min-w-0 flex-1 overflow-x-auto whitespace-nowrap text-soft ${caret ? "caret" : ""}`}>{command}</code>
      <button
        onClick={copy}
        className="shrink-0 rounded-md border border-line px-2 py-1 text-[11px] text-muted transition-colors hover:text-ink"
        aria-label={`Copy command: ${command}`}
      >
        {copied ? "copied ✓" : "copy"}
      </button>
    </div>
  );
}
