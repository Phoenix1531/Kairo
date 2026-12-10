// The 14 utilities, from crates/kairo-core (ids, names), crates/kairo-config
// (default shortcuts) and the README (what each does). Keep in sync on release.
// Order is the site's order: the originals, most striking first, then the
// essentials people already know from other tools.

export type Utility = {
  id: string;
  name: string;
  tagline: string;
  description: string;
  points: string[];
  /** Keys of the default shortcut, or how it's opened. */
  keys?: string[];
  trigger?: string;
  /** A Kairo original: PowerToys has nothing like it. */
  original?: boolean;
  beta?: boolean;
  shot: string;
  /** Looping clips of each variant (an .mp4 with its poster beside it as
   *  .webp); the first stands in for the screenshot on the features page. */
  effects?: { name: string; video: string }[];
};

export const utilities: Utility[] = [
  {
    id: "voice-typing",
    name: "Voice Typing",
    tagline: "speak into any text box.",
    description: "Click into any text box, press the shortcut and talk. Kairo types what you said, in any app. Speech recognition runs on your computer, filters out background noise and stops by itself when you pause.",
    points: ["Runs offline (Moonshine)", "Filters background noise", "One-time model download, 32 or 67 MB"],
    keys: ["Super", "Space"],
    original: true,
    shot: "/shots/voice-typing.webp",
  },
  {
    id: "draw",
    name: "Draw on Screen",
    tagline: "annotate anything. live.",
    description: "Draw, circle or highlight right over your live screen during a call, a demo or a video. Press the shortcut again to click through to your apps; the drawing stays put.",
    points: ["Stylus pressure", "Pen, highlighter, eraser", "Copy or save with the drawing"],
    keys: ["Super", "Shift", "D"],
    original: true,
    shot: "/shots/draw.webp",
  },
  {
    id: "app-manager",
    name: "App Manager",
    tagline: "see what's really eating your disk.",
    description: "Every app, however it was installed (apt, snap, Flatpak, AppImage, /opt), with its true size including the data it keeps in your home folder. Plus the leftovers of apps you removed long ago.",
    points: ["Removal commands that match apt", "Leftovers of removed apps", "Everything to the Trash, never deleted"],
    trigger: "from the hub",
    original: true,
    shot: "/shots/app-manager.webp",
  },
  {
    id: "notch",
    name: "Kairo Notch",
    tagline: "your clock has more up its sleeve.",
    description: "Click the clock in the top bar and a notch drops down with six small tools: notes, a Pomodoro timer, music controls, live system stats, a speed test and an image and PDF converter.",
    points: ["Pomodoro counts down in the notch", "Controls any app's music", "Image & PDF compressor"],
    trigger: "click the clock",
    original: true,
    shot: "/shots/notch.webp",
  },
  {
    id: "screen-time",
    name: "Screen Time",
    tagline: "where the day went. only you see it.",
    description: "Which apps you used today and over the last 7 days, and a daily limit per app if you want one, like 45 minutes of Chrome with a notification when time's up. It records app names only, never window titles; idle time doesn't count, and nothing leaves your computer.",
    points: ["App timers: \"29m / 45m\" today", "Off until you turn it on", "Per-app opt-out, one-click clear"],
    trigger: "from the hub",
    original: true,
    shot: "/shots/screen-time.webp",
  },
  {
    id: "idle-screen",
    name: "Idle Screen",
    tagline: "step away. come back to something calm.",
    description: "A modern screensaver in five styles: drifting clock, your text in 3D, aurora, bouncing logo or your photos. Never over videos, music or games.",
    points: ["Five styles", "Steps aside for media", "First key still reaches your app"],
    trigger: "after a few idle minutes",
    original: true,
    shot: "/shots/idle-screen.webp",
  },
  {
    id: "closing-effect",
    name: "Closing Window Effect",
    tagline: "close windows with a little drama.",
    description: "App windows burn away, dissolve with a glowing edge, break into pixels, switch off like an old TV or glide back and fade as they close. Pick the effect and its speed, and try it in the hub.",
    points: ["Five effects", "Four speeds", "Dialogs and menus stay as they are"],
    trigger: "as windows close",
    original: true,
    shot: "/shots/closing-effect.webp",
    effects: [
      { name: "fire", video: "/shots/closing-effect/fire.mp4" },
      { name: "dissolve", video: "/shots/closing-effect/dissolve.mp4" },
      { name: "pixelate", video: "/shots/closing-effect/pixelate.mp4" },
      { name: "old tv", video: "/shots/closing-effect/tv.mp4" },
      { name: "glide", video: "/shots/closing-effect/glide.mp4" },
    ],
  },
  {
    id: "text-extractor",
    name: "Text Extractor",
    tagline: "copy text out of anything on screen.",
    description: "Drag over a video, a screenshot, a locked PDF or an error dialog and copy its text. The OCR runs offline and keeps code indentation intact.",
    points: ["Offline OCR, tuned for screens", "Keeps indentation", "Nothing is uploaded"],
    keys: ["Super", "Shift", "T"],
    shot: "/shots/text-extractor.webp",
  },
  {
    id: "clipboard",
    name: "Clipboard Manager",
    tagline: "find the thing you copied an hour ago.",
    description: "A searchable history of text, images and copied files. Pin what matters, paste anything back in one keystroke.",
    points: ["Skips password-manager copies", "Images and files, not just text", "Ignore list per app"],
    keys: ["Super", "V"],
    shot: "/shots/clipboard.webp",
  },
  {
    id: "quick-launcher",
    name: "Quick Launcher",
    tagline: "one box. apps, files, sums, commands.",
    description: "Open apps, files and folders, do quick maths, run a command in a terminal or search the web, all from the same box.",
    points: ["12*4 answers as you type", "> htop runs in a terminal", "Files and folders in your home"],
    keys: ["Super", "R"],
    shot: "/shots/quick-launcher.webp",
  },
  {
    id: "color-picker",
    name: "Color Picker",
    tagline: "the exact pixel. not the one next to it.",
    description: "Freeze the screen and pick any pixel, sharp on HiDPI and fractional scaling. Copy it as HEX, RGB, HSL, OKLCH and more.",
    points: ["Loupe with pixel grid", "Contrast check", "History of picks"],
    keys: ["Super", "Shift", "C"],
    shot: "/shots/color-picker.webp",
  },
  {
    id: "power-rename",
    name: "Power Rename",
    tagline: "rename 300 files. undo if you blink.",
    description: "Search and replace (or regex), case changes, numbering and dates, with a live preview that flags clashes. Never overwrites, and the last batch can be undone.",
    points: ["Live preview", "Regex, numbering, dates", "One-step undo"],
    trigger: "Files → right-click → Scripts",
    shot: "/shots/power-rename.webp",
  },
  {
    id: "volume-booster",
    name: "Volume Booster",
    tagline: "louder than 100%.",
    description: "When 100% isn't loud enough, take your speakers or headphones up to 200%. A slider and 100 / 125 / 150 / 200% presets; PipeWire does the amplifying, and GNOME's volume keys respect it.",
    points: ["Up to 200%", "Presets or a slider", "Works with GNOME's volume keys"],
    trigger: "from the hub",
    shot: "/shots/volume-booster.webp",
  },
  {
    id: "emoji-picker",
    name: "Emoji & Symbols",
    tagline: "→ ✓ © ½ 🙂, without the googling.",
    description: "Search emoji and Unicode symbols by name or keyword and drop them straight into the app you were typing in.",
    points: ["Skin tones remembered", "Arrows, maths, currency", "Inserts where you were"],
    keys: ["Ctrl", "."],
    shot: "/shots/emoji-picker.webp",
  },
];

export const originals = utilities.filter((u) => u.original);
export const essentials = utilities.filter((u) => !u.original);
