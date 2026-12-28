// Copies the Lily theme stylesheets this app offers into static/ (git-ignored).
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const from = join(root, "node_modules/@lilydesignsystem/themes/dist");
const to = join(root, "static/assets/themes");
const themes = [
  "light",
  "dark",
  "light-high-contrast",
  "dark-high-contrast",
  "united-kingdom-government-digital-service",
  "united-kingdom-national-health-service-england-for-practitioners",
];
mkdirSync(to, { recursive: true });
for (const theme of themes)
  copyFileSync(join(from, `${theme}.css`), join(to, `${theme}.css`));
