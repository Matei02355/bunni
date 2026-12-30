import sharp from "sharp";
import pngToIco from "png-to-ico";
import { copyFile, writeFile } from "node:fs/promises";
const original = "assets/bunni.svg";
await copyFile(original, "ui/bunni.svg");
const render = (size) =>
  sharp(original).resize(size).ensureAlpha().png().toBuffer();
for (const size of [16, 32, 48, 128]) {
  await writeFile(`extension/icons/${size}.png`, await render(size));
}
for (const size of [32, 128, 256, 512]) {
  const name = size === 512 ? "icon" : `${size}x${size}`;
  await writeFile(`src-tauri/icons/${name}.png`, await render(size));
}
await writeFile("src-tauri/icons/icon.ico", await pngToIco(await render(512)));
