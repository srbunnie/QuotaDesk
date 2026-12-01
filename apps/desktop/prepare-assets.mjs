import { cpSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "../..");
const source = join(repo, "src/QuotaDesk/assets");
const target = join(here, "ui/assets");
mkdirSync(join(target, "office"), { recursive: true });
cpSync(join(source, "office/manifest.json"), join(target, "office/manifest.json"));
cpSync(join(source, "office/voxel-loft.png"), join(target, "office/voxel-loft.png"));
// The "Retrô" look: the original three-desk office plate, windows left transparent for the sky.
cpSync(join(source, "voxel-office.png"), join(target, "office/voxel-office.png"));
for (const provider of ["codex", "claude", "antigravity", "magnific", "figma", "openrouter"]) {
  const poses = join(target, "providers", provider, "poses");
  mkdirSync(poses, { recursive: true });
  for (const pose of ["type-a", "type-b", "blink", "look", "wait", "coffee", "sip", "sleep", "stretch", "nosig-a", "nosig-b", "chair"]) {
    const file = join(source, "providers", provider, "poses", `${pose}.png`);
    try { cpSync(file, join(poses, `${pose}.png`)); } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
  }
  const logoDirectory = join(target, "logos");
  mkdirSync(logoDirectory, { recursive: true });
  try { cpSync(join(source, `${provider}-logo.png`), join(logoDirectory, `${provider}.png`)); } catch (error) {
    if (error.code !== "ENOENT") throw error;
  }
}
const fontDirectory = join(target, "fonts");
mkdirSync(fontDirectory, { recursive: true });
for (const font of ["Roboto-Regular.ttf", "Roboto-Medium.ttf", "Roboto-Bold.ttf", "JetBrainsMono-Regular.ttf", "JetBrainsMono-Bold.ttf", "Exo2-Regular.ttf", "Exo2-SemiBold.ttf", "Exo2-Bold.ttf"]) {
  cpSync(join(source, "fonts", font), join(fontDirectory, font));
}
console.log("Copied local Loft plate, provider poses/logos and panel fonts.");
