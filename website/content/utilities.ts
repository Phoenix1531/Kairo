// The 19 utilities, from crates/kairo-core (ids, names), crates/kairo-config
// (default shortcuts) and the README (what each does). Keep in sync on release.
//
// Order is the site's order and it is deliberate: the four flagships first,
// then the rest. `points` and the shortcut carry each tool's real technical
// detail (capabilities, limits, formats); `tagline` and `description` are the
// presentation layer.

export type Utility = {
  id: string;
  name: string;
  /** The feature headline: one line under the name. */
  tagline: string;
  description: string;
  points: string[];
  /** Keys of the default shortcut, or how it's opened. */
  keys?: string[];
  trigger?: string;
  /** One of the three flagships, presented with stronger visual weight. */
  flagship?: boolean;
  beta?: boolean;
  /** Omitted until there's a screenshot. */
  shot?: string;
  /** A looping clip shown instead of `shot`, which is its poster: the same
   *  file name, .mp4 and .webp. */
  video?: string;
  /** Looping clips of each variant, an .mp4 with its poster beside it. */
  effects?: { name: string; video: string }[];
  /** Screenshots of each section, shown as a slideshow instead of `shot`. */
  slides?: { name: string; caption: string; src: string }[];
  /** Small cards under the feature: a picture, a name and a line each. */
  gallery?: { name: string; title: string; img: string; line: string }[];
};

export const utilities: Utility[] = [
  {
    id: "notch",
    name: "Kairo Notch",
    tagline: "Your everyday tools, one click away.",
    description:
      "The clock becomes a notch. Click it and six tools open right under the top bar: notes, a focus timer, music controls, live system stats, a speed test and the File Kit. No window to hunt for, no app to switch to: the panel is there when you want it and gone when you don't.",
    points: ["Compact interface with six built-in tools", "Pomodoro counts down in the notch", "Controls any app's music", "Image & PDF compressor"],
    trigger: "click the clock",
    flagship: true,
    shot: "/shots/notch.webp",
    slides: [
      { name: "Notes", caption: "Notes and checklists, saved as you type. Open the panel, start typing, close it.", src: "/shots/notch/notes.webp" },
      { name: "Focus", caption: "A Pomodoro timer that counts down in the top bar, where you can see it.", src: "/shots/notch/pomodoro.webp" },
      { name: "Music", caption: "Control whatever is playing, or point it at your own music folder.", src: "/shots/notch/music.webp" },
      { name: "System", caption: "CPU, memory, network, battery and the busiest apps, live.", src: "/shots/notch/system.webp" },
      { name: "Speed Test", caption: "Check your internet speed without opening a browser.", src: "/shots/notch/speed.webp" },
      { name: "File Kit", caption: "Convert, compress and combine images and PDFs by dropping them in.", src: "/shots/notch/convert.webp" },
    ],
  },
  {
    id: "app-manager",
    name: "Kairo App Manager",
    tagline: "Take control of your installed applications.",
    description:
      "See exactly how much storage your applications use, manage software across different package formats, and find leftover files from previously uninstalled apps. Get a clearer picture of what's taking up space on your system.",
    points: ["True size, including data in your home folder", "apt, snap, Flatpak, AppImage and /opt", "Finds leftovers of removed apps", "Removals match apt, files go to the Trash"],
    trigger: "from the hub",
    flagship: true,
    shot: "/shots/app-manager.webp",
  },
  {
    id: "voice-typing",
    name: "Kairo Voice to Text",
    tagline: "Speak naturally. Type everywhere.",
    description:
      "Turn your speech into text directly inside your applications using local speech recognition. No cloud transcription required. Just activate it with a shortcut, speak naturally, and let Kairo handle the typing.",
    points: ["Runs offline, nothing uploaded", "Filters background noise", "Your choice of model, with over 70 languages in TinyASR", "Types into any app"],
    keys: ["Super", "Space"],
    flagship: true,
    shot: "/shots/voice-typing.webp",
    video: "/shots/voice-typing.mp4",
  },
  {
    id: "cat",
    name: "Kairo Cats",
    tagline: "Four little companions. Pick the one you love.",
    description:
      "A pixel cat that lives on your desktop, with a real personality: Madhav makes you feel better, Chiku makes you laugh, Professor Whiskers makes you smile through sarcasm, and Mochi makes you want to give her endless pets. They walk on your windows, react to your battery and Wi-Fi, and greet you each morning.",
    points: ["Four characters, four personalities", "Pet, drag and watch them react", "Never sees what you type"],
    trigger: "always around (off until you turn it on)",
    flagship: true,
    shot: "/shots/kairo-cat.webp",
    video: "/shots/kairo-cat.mp4",
    gallery: [
      { name: "Madhav", title: "The wise one", img: "/shots/cats/madhav.png", line: "Calm, gentle and a little philosophical. Meditates, plays his flute and reminds you to take a break." },
      { name: "Professor Whiskers", title: "The lazy intellectual", img: "/shots/cats/professor.png", line: "Would rather be asleep. Reads upside down, judges your CPU usage and dozes off mid-sentence." },
      { name: "Mochi", title: "The drama queen", img: "/shots/cats/mochi.png", line: "Wants all your attention. Begs for pets, flops when ignored, and loves you more every day." },
    ],
  },
  {
    id: "quick-launcher",
    name: "Quick Launcher",
    tagline: "Find anything. Launch everything.",
    description:
      "Find applications, search files, calculate expressions, open folders, run terminal commands, and search the web from one convenient launcher.",
    points: ["12*4 answers as you type", "> htop runs in a terminal", "Files and folders in your home"],
    keys: ["Super", "R"],
    shot: "/shots/quick-launcher.webp",
    video: "/shots/quick-launcher.mp4",
  },
  {
    id: "clipboard",
    name: "Clipboard Manager",
    tagline: "Your clipboard should remember more than one thing.",
    description:
      "Search and retrieve previously copied text, images, and files. Pin important items and access your clipboard history whenever you need it.",
    points: ["Skips password-manager copies", "Images and files, not just text", "Ignore list per app"],
    keys: ["Super", "V"],
    shot: "/shots/clipboard.webp",
    video: "/shots/clipboard.mp4",
  },
  {
    id: "draw",
    name: "Draw on Screen",
    tagline: "Make your point without interrupting your workflow.",
    description:
      "Draw, highlight, circle, and annotate anything on your screen. Perfect for presentations, tutorials, meetings, and quick explanations.",
    points: ["Stylus pressure", "Pen, highlighter, eraser", "Copy or save with the drawing"],
    keys: ["Super", "Shift", "D"],
    shot: "/shots/draw.webp",
    video: "/shots/draw.mp4",
  },
  {
    id: "text-extractor",
    name: "Text Extractor",
    tagline: "Copy text from almost anything on your screen.",
    description:
      "Extract text from screenshots, videos, PDFs, and other on-screen content using local OCR. Copy what you need without manually typing it out.",
    points: ["Offline OCR, tuned for screens", "Keeps code indentation", "Nothing is uploaded"],
    keys: ["Super", "Shift", "T"],
    shot: "/shots/text-extractor.webp",
    video: "/shots/text-extractor.mp4",
  },
  {
    id: "power-rename",
    name: "Power Rename",
    tagline: "Rename hundreds of files without the repetitive work.",
    description:
      "Batch rename files using search and replace, regular expressions, numbering, case changes, and date-based patterns. Preview changes before applying them.",
    points: ["Live preview", "Regex, numbering, dates", "One-step undo"],
    trigger: "Files → right-click → Scripts",
    shot: "/shots/power-rename.webp",
    video: "/shots/power-rename.mp4",
  },
  {
    id: "color-picker",
    name: "Color Picker",
    tagline: "Get the exact color, down to the pixel.",
    description:
      "Pick colors directly from your screen with precision. Copy them in HEX, RGB, HSL, OKLCH, and other supported formats.",
    points: ["Loupe with pixel grid", "Sharp on HiDPI and fractional scaling", "History of picks"],
    keys: ["Super", "Shift", "C"],
    shot: "/shots/color-picker.webp",
    video: "/shots/color-picker.mp4",
  },
  {
    id: "screen-time",
    name: "Screen Time",
    tagline: "Understand where your time actually goes.",
    description:
      "Track your application usage, review daily and weekly activity, and optionally set usage limits to stay focused throughout the day.",
    points: ["App timers: \"29m / 45m\" today", "Off until you turn it on", "Records app names only, never window titles", "Per-app opt-out, one-click clear"],
    trigger: "from the hub",
    shot: "/shots/screen-time.webp",
  },
  {
    id: "volume-booster",
    name: "Volume Booster",
    tagline: "Sometimes 100% just isn't enough.",
    description:
      "Push your speakers or headphones beyond the standard volume limit with amplification up to 200%. Adjust your audio levels with simple controls.",
    points: ["Up to 200%", "Presets or a slider", "Works with GNOME's volume keys"],
    trigger: "from the hub",
    shot: "/shots/volume-booster.webp",
  },
  {
    id: "idle-screen",
    name: "Idle Screen",
    tagline: "Give your desktop a little personality.",
    description:
      "Transform your idle desktop with five visual styles, including clocks, 3D text, aurora effects, bouncing logos, and your own photos.",
    points: ["Five styles", "Steps aside for media", "First key still reaches your app"],
    trigger: "after a few idle minutes",
    shot: "/shots/idle-screen.webp",
    video: "/shots/idle-screen.mp4",
  },
  {
    id: "always-on-top",
    name: "Always On Top",
    tagline: "Keep it where you can see it.",
    description:
      "Pin a video, a call or your notes above every other window while you work underneath. A colored border shows what's pinned, and the same shortcut lets it go.",
    points: ["One shortcut to pin and unpin", "Border color and thickness", "Pin as many as you like"],
    keys: ["Super", "Ctrl", "T"],
    shot: "/shots/always-on-top.webp",
    video: "/shots/always-on-top.mp4",
  },
  {
    id: "window-zones",
    name: "Window Zones",
    tagline: "A place for every window.",
    description:
      "Divide each monitor into zones and drop windows straight into them. Hold Shift while you drag and the zones light up. Start from a ready-made layout, or split and merge your own in the editor.",
    points: ["A layout for each monitor", "Drop between two zones to fill both", "Move between zones with Super + Ctrl + arrows", "Visual layout editor"],
    keys: ["Shift", "drag"],
    shot: "/shots/window-zones.webp",
    video: "/shots/window-zones.mp4",
  },
  {
    id: "desktop-cube",
    name: "Desktop Cube",
    tagline: "Your workspaces, in 3D.",
    description:
      "Workspaces become the sides of a cube that turns as you switch. Use your shortcut, swipe on the touchpad or drag the top bar, and see them fold around you in the Activities overview.",
    points: ["Turns with shortcuts, swipes and drags", "Folds the overview too", "Adjustable speed"],
    trigger: "as you switch workspaces",
    shot: "/shots/desktop-cube.webp",
    video: "/shots/desktop-cube.mp4",
  },
  {
    id: "magic-lamp",
    name: "Magic Lamp Effect",
    tagline: "Minimize like a genie.",
    description:
      "Minimized windows pour into their dock icon, and pour back out when you restore them. It follows your dock to whichever side of the screen it's on.",
    points: ["Minimize and restore", "Follows the dock", "Adjustable speed"],
    trigger: "as you minimize",
    shot: "/shots/magic-lamp.webp",
    video: "/shots/magic-lamp.mp4",
  },
  {
    id: "closing-effect",
    name: "Closing Effects",
    tagline: "Even closing a window can look good.",
    description:
      "Add character to your desktop with five window-closing animations. Choose your preferred visual effect and adjust its speed.",
    points: ["Five effects", "Four speeds", "Dialogs and menus stay as they are"],
    trigger: "as windows close",
    shot: "/shots/closing-effect.webp",
    video: "/shots/closing-effect.mp4",
    effects: [
      { name: "fire", video: "/shots/closing-effect/fire.mp4" },
      { name: "dissolve", video: "/shots/closing-effect/dissolve.mp4" },
      { name: "pixelate", video: "/shots/closing-effect/pixelate.mp4" },
      { name: "old tv", video: "/shots/closing-effect/tv.mp4" },
      { name: "glide", video: "/shots/closing-effect/glide.mp4" },
    ],
  },
  {
    id: "emoji-picker",
    name: "Emoji & Symbols",
    tagline: "Find the symbol. Insert it. Keep moving.",
    description:
      "Quickly search and insert emoji, mathematical characters, currency symbols, and Unicode characters directly into your active application.",
    points: ["Skin tones remembered", "Arrows, maths, currency", "Inserts where you were"],
    keys: ["Ctrl", "."],
    shot: "/shots/emoji-picker.webp",
    video: "/shots/emoji-picker.mp4",
  },
];

export const flagship = utilities.filter((u) => u.flagship);
export const rest = utilities.filter((u) => !u.flagship);
