import type { Summary } from "./summary";

const sans = '"Plus Jakarta Sans Variable", sans-serif';
const mono = '"Roboto Mono Variable", monospace';
const accent = "#ffec78";
const pale = "#f4f7ff";

// Original ERAM-style schematic. The map and flights are illustrative and
// fixed across reports, independent of user data or actual traffic.
function scope(ctx: CanvasRenderingContext2D) {
  ctx.save();
  ctx.fillStyle = "#03051a";
  ctx.fillRect(0, 0, 1080, 1350);

  function line(path: string, color: string, width = 2) {
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.stroke(new Path2D(path));
  }
  const boundary = "#52678a";
  line(
    "M330 0L590 165 667 160 768 335 1080 383 M590 165L660 0 M768 335L675 495 475 526 291 404 0 461 M675 495L850 620 1080 552 M850 620L878 792 M667 160L895 110 988 0 M895 110L1000 242 1080 212",
    boundary,
  );
  ctx.setLineDash([9, 8]);
  line(
    "M485 431L845 250 928 130 992 0 M675 495L845 250 1080 260 M565 30L845 250 905 459 1080 552 M660 0L928 130 1080 111",
    "#38557b",
  );
  ctx.setLineDash([]);
  for (const [x, y] of [
    [845, 250],
    [928, 130],
    [905, 459],
    [675, 495],
    [584, 381],
    [659, 103],
  ]) {
    line(`M${x} ${y - 7}l7 12h-14Z`, "#79a7c7", 2);
  }

  // Keep the text area quiet while the sector map runs to the edges.
  const fade = ctx.createLinearGradient(0, 0, 1080, 0);
  fade.addColorStop(0, "#03051afc");
  fade.addColorStop(0.48, "#03051ae8");
  fade.addColorStop(0.74, "#03051a36");
  fade.addColorStop(1, "#03051a00");
  ctx.fillStyle = fade;
  ctx.fillRect(0, 0, 1080, 1350);
  const below = ctx.createLinearGradient(0, 340, 0, 725);
  below.addColorStop(0, "#03051a00");
  below.addColorStop(0.45, "#060c23db");
  below.addColorStop(1, "#090f24");
  ctx.fillStyle = below;
  ctx.fillRect(0, 340, 1080, 1010);

  function target(x: number, y: number, angle: number, color: string) {
    ctx.save();
    ctx.translate(x, y);
    ctx.rotate(angle);
    line("M12 0H112", color, 2);
    line("M-11 0L0 -10 11 0 0 10Z M-17 0H17 M0 -5V5", color, 2.5);
    for (let i = 1; i <= 4; i++) {
      ctx.globalAlpha = 1 - i * 0.19;
      ctx.fillStyle = color;
      ctx.fillRect(-i * 17 - 6, -3, 6, 6);
    }
    ctx.restore();
  }
  const tracked = "#fff340";
  const other = "#a8d6e9";
  ctx.font = `600 26px ${mono}`;
  function block(x: number, y: number, lines: string[], color: string) {
    ctx.fillStyle = color;
    lines.forEach((value, i) => ctx.fillText(value, x, y + i * 27));
  }
  target(956, 196, 2.76, tracked);
  line("M946 186L877 117", tracked);
  block(751, 61, ["UAL426", "340C", "613 462", "KSFO"], tracked);
  target(706, 282, -0.83, other);
  line("M716 292L770 346", other);
  block(780, 320, ["SWA821", "330C", "452 438"], other);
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

  scope(ctx);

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

  ctx.fillStyle = accent;
  ctx.fillRect(78, 76, 13, 37);
  text(`UNWRAPPED  /  ${card.year}`, 113, 108, 39, accent, 600, true);
  text(card.subject, 72, 320, 147, pale, 550);
  if (card.preview) text("PREVIEW", 80, 393, 35, "#95d7ff", 500, true);
  else if (card.asOf) text(`YTD · ${card.asOf.toUpperCase()}`, 80, 393, 32, "#95d7ff", 550, true);
  text(card.headline[1], 70, 605, 148, accent, 934);
  text(card.headline[0], 80, 684, 46, pale, 915);
  for (const [i, [label, value]] of card.details.entries()) {
    const y = 768 + 144 * i;
    ctx.fillStyle = "#8aa0cc67";
    ctx.fillRect(80, y, 920, 2);
    text(label, 80, y + 90, 41, "#b7cce3", 395, true);
    text(value, 1000, y + 95, 63, pale, 500, false, true);
  }
  ctx.fillStyle = "#8aa0cc67";
  ctx.fillRect(80, 1200, 920, 2);
  text("vNAS Stats", 80, 1290, 42, pale, 360);
  text("vnas-stats.com", 1000, 1288, 34, accent, 500, true, true);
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
