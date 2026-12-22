import type { Metric, Summary } from "./summary";

const sans = '"Plus Jakarta Sans Variable", sans-serif';
const mono = '"Roboto Mono Variable", monospace';
const accent = "#ffec78";
const pale = "#f4f7ff";

// Original ERAM-style schematic. The map and flights are illustrative and
// fixed across reports, independent of user data or actual traffic.
function scope(ctx: CanvasRenderingContext2D) {
  ctx.save();
  ctx.fillStyle = "#03051a";
  ctx.fillRect(0, 0, 1080, ctx.canvas.height);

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
  ctx.fillRect(0, 0, 1080, ctx.canvas.height);
  const below = ctx.createLinearGradient(0, 340, 0, 725);
  below.addColorStop(0, "#03051a00");
  below.addColorStop(0.45, "#060c23db");
  below.addColorStop(1, "#090f24");
  ctx.fillStyle = below;
  ctx.fillRect(0, 340, 1080, ctx.canvas.height - 340);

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
async function frame(card: Pick<Summary, "year" | "subject" | "preview" | "asOf">, height: number) {
  await Promise.all([
    document.fonts.load(`800 96px ${sans}`),
    document.fonts.load(`600 36px ${mono}`),
  ]);
  const canvas = document.createElement("canvas");
  canvas.width = 1080;
  canvas.height = height;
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
  ctx.fillStyle = "#8aa0cc67";
  ctx.fillRect(80, height - 150, 920, 2);
  text("vNAS Stats", 80, height - 60, 42, pale, 360);
  text("vnas-stats.com", 1000, height - 62, 34, accent, 500, true, true);
  return { canvas, ctx, text };
}

export async function makePoster(card: Summary): Promise<Blob> {
  const { canvas, ctx, text } = await frame(card, 1350);
  text(card.headline[1], 70, 605, 148, accent, 934);
  text(card.headline[0], 80, 684, 46, pale, 915);
  for (const [i, [label, value]] of card.details.entries()) {
    const y = 768 + 144 * i;
    ctx.fillStyle = "#8aa0cc67";
    ctx.fillRect(80, y, 920, 2);
    text(label, 80, y + 90, 41, "#b7cce3", 395, true);
    text(value, 1000, y + 95, 63, pale, 500, false, true);
  }
  return encode(canvas);
}

// A custom selection can include every stat. Give long values (including the
// three callsigns) their own lines instead of shrinking them into a fixed card.
export async function makeSelectionPoster(
  year: number,
  asOf: string | undefined,
  metrics: Metric[],
  note?: string,
): Promise<Blob> {
  const rows = metrics.map(([label, value], i) => {
    const lines = value.split("\n");
    const stacked = i === 0 || lines.length > 1 || label.length > 23 || value.length > 23;
    const height = stacked ? (i === 0 ? 240 : 158) + 62 * (lines.length - 1) : 108;
    return { label, lines, stacked, height };
  });
  let y = 456;
  const height = y + rows.reduce((sum, row) => sum + row.height, 0) + (note ? 124 : 0) + 150;
  const { canvas, ctx, text } = await frame(
    { year, subject: "My year", preview: false, asOf },
    height,
  );
  for (const [index, row] of rows.entries()) {
    const first = index === 0;
    ctx.fillStyle = "#8aa0cc67";
    ctx.fillRect(80, y, 920, 2);
    text(
      row.label,
      80,
      y + (row.stacked ? 54 : 68),
      first ? 42 : 34,
      "#b7cce3",
      row.stacked ? 920 : 468,
      true,
    );
    if (row.stacked) {
      row.lines.forEach((line, i) => {
        text(
          line,
          80,
          y + (first ? (row.lines.length > 1 ? 160 : 190) : 122) + i * 62,
          first && row.lines.length === 1 ? 114 : 48,
          first ? accent : pale,
          920,
        );
      });
    } else {
      text(row.lines[0], 1000, y + 70, 46, pale, 425, false, true);
    }
    y += row.height;
  }
  if (note) {
    note.split("\n").forEach((line, i) => text(line, 80, y + 45 + i * 40, 30, "#b7cce3", 920));
  }
  return encode(canvas);
}

export function supportsPngCopy() {
  return (
    !!navigator.clipboard?.write &&
    typeof ClipboardItem !== "undefined" &&
    (ClipboardItem.supports?.("image/png") ?? true)
  );
}

function encode(canvas: HTMLCanvasElement): Promise<Blob> {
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
