import type { Summary } from "./summary";

const sans = '"Plus Jakarta Sans Variable", sans-serif';
const mono = '"Roboto Mono Variable", monospace';
const mint = "#64f5bc";
const pale = "#eafff7";

function radar(ctx: CanvasRenderingContext2D) {
  ctx.save();
  ctx.translate(878, 235);
  const turn = Math.PI * 2;
  const glow = ctx.createRadialGradient(0, 0, 0, 0, 0, 620);
  glow.addColorStop(0, "#18efa143");
  glow.addColorStop(1, "#18efa100");
  ctx.fillStyle = glow;
  ctx.fillRect(-620, -620, 1240, 1240);
  ctx.lineWidth = 2;
  ctx.strokeStyle = "#76eab948";
  for (let r = 80; r <= 560; r += 80) {
    ctx.beginPath();
    ctx.arc(0, 0, r, 0, turn);
    ctx.stroke();
  }
  for (let i = 0; i < 120; i++) {
    ctx.rotate(turn / 120);
    ctx.beginPath();
    ctx.moveTo(i % 10 === 0 ? 0 : 303, 0);
    ctx.lineTo(i % 10 === 0 ? 570 : 320, 0);
    ctx.stroke();
  }
  const sweep = ctx.createConicGradient(Math.PI, 0, 0);
  sweep.addColorStop(0, "#4affad00");
  sweep.addColorStop(0.74, "#4affad00");
  sweep.addColorStop(1, "#4affad55");
  ctx.beginPath();
  ctx.arc(0, 0, 320, 0, turn);
  ctx.fillStyle = sweep;
  ctx.fill();
  ctx.fillStyle = mint;
  ctx.fillRect(-320, -2, 320, 4);
  ctx.beginPath();
  ctx.arc(0, 0, 9, 0, turn);
  ctx.fill();
  ctx.restore();
}

// Draw only the approved values. Never capture the signed-in page or its navigation.
export async function makePoster(card: Summary): Promise<Blob> {
  await Promise.all([
    document.fonts.load(`800 96px ${sans}`),
    document.fonts.load(`600 36px ${mono}`),
  ]);
  const canvas = document.createElement("canvas");
  canvas.width = 1080;
  canvas.height = 1350;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Canvas unavailable");

  const background = ctx.createLinearGradient(0, 0, 580, 1350);
  background.addColorStop(0, "#082a30");
  background.addColorStop(1, "#06131f");
  ctx.fillStyle = background;
  ctx.fillRect(0, 0, 1080, 1350);
  radar(ctx);

  const text = (
    value: string,
    x: number,
    y: number,
    size: number,
    color: string,
    width: number,
    code = false,
    right = false,
  ) => {
    const font = (px: number) => (code ? `600 ${px}px ${mono}` : `800 ${px}px ${sans}`);
    ctx.font = font(size);
    const measured = ctx.measureText(value).width;
    if (measured > width) ctx.font = font(Math.floor((size * width) / measured));
    ctx.fillStyle = color;
    ctx.textAlign = right ? "right" : "left";
    ctx.fillText(value, x, y, width);
  };

  ctx.fillStyle = mint;
  ctx.fillRect(78, 76, 13, 37);
  text(`UNWRAPPED  /  ${card.year}`, 113, 108, 39, mint, 600, true);
  text(card.subject, 72, 320, 147, pale, 780);
  if (card.preview) text("PREVIEW", 80, 393, 35, "#ffd386", 500, true);
  text(card.headline[1], 70, 605, 148, mint, 934);
  text(card.headline[0], 80, 684, 46, pale, 915);
  for (const [i, [label, value]] of card.details.entries()) {
    const y = 768 + 144 * i;
    ctx.fillStyle = "#9dc7c856";
    ctx.fillRect(80, y, 920, 2);
    text(label, 80, y + 90, 41, "#b8d5d7", 395, true);
    text(value, 1000, y + 95, 63, pale, 500, false, true);
  }
  ctx.fillStyle = "#9dc7c856";
  ctx.fillRect(80, 1200, 920, 2);
  text("vNAS Stats", 80, 1290, 42, pale, 360);
  text("vnas-stats.com", 1000, 1288, 34, mint, 500, true, true);
  return new Promise((resolve, reject) => {
    // Some browsers defer toBlob until an idle frame, even on a detached canvas.
    // Fall back to synchronous encoding only when that callback stalls.
    const timer = window.setTimeout(() => {
      try {
        const data = atob(canvas.toDataURL("image/png").split(",")[1]);
        const bytes = new Uint8Array(data.length);
        for (let i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
        resolve(new Blob([bytes], { type: "image/png" }));
      } catch (error) {
        reject(error);
      }
    }, 1200);
    canvas.toBlob((blob) => {
      window.clearTimeout(timer);
      if (blob) resolve(blob);
      else reject(new Error("PNG unavailable"));
    }, "image/png");
  });
}
