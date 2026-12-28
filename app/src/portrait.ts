// Desenha a imagem do retrato e salva onde a pessoa escolher. Nada sai do PC.
import { deviceName, headline, PART_NAMES, portrait, when, type Outcome } from "./bench";

const SIZE = 1080;
const MARGIN = 64;
/** Centro e tamanho do anel na imagem. */
const RING = { x: 541, y: 524, size: 636 };

interface PickerWindow {
  showSaveFilePicker(options: object): Promise<FileSystemFileHandle>;
}

/** Pede o lugar primeiro: o Windows só abre a janela logo depois do clique. */
export async function savePortrait(result: Outcome, record: boolean): Promise<void> {
  const date = new Date(result.id);
  const day = [date.getFullYear(), date.getMonth() + 1, date.getDate()]
    .map((part) => String(part).padStart(2, "0"))
    .join("-");
  let file: FileSystemFileHandle;
  try {
    file = await (window as unknown as PickerWindow).showSaveFilePicker({
      suggestedName: `Coolhead ${PART_NAMES[result.part].toLowerCase()} ${day}.png`,
      types: [{ description: "Imagem PNG", accept: { "image/png": [".png"] } }],
    });
  } catch (error) {
    if (error instanceof DOMException && error.name === "AbortError") return;
    throw error;
  }
  const canvas = await drawPortrait(result, record);
  const image = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/png"));
  if (!image) throw new Error("imagem vazia");
  const writer = await file.createWritable();
  await writer.write(image);
  await writer.close();
}

export async function drawPortrait(result: Outcome, record: boolean): Promise<HTMLCanvasElement> {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = SIZE;
  const pen = canvas.getContext("2d")!;
  const style = getComputedStyle(document.documentElement);
  const color = (name: string) => style.getPropertyValue(`--${name}`).trim();
  const font = (weight: number, size: number) =>
    `${weight} ${size}px "Figtree Variable", "Segoe UI", sans-serif`;
  await Promise.all([300, 500, 600].map((weight) => document.fonts.load(font(weight, 40))));

  const text = (value: string, x: number, y: number, look: string, fill: string, right = false) => {
    pen.font = look;
    pen.fillStyle = color(fill);
    pen.textAlign = right ? "right" : "left";
    pen.fillText(value, x, y);
  };
  /** Desenha com outra origem e escala. */
  const at = (x: number, y: number, scale: number, draw: () => void) => {
    pen.save();
    pen.translate(x, y);
    pen.scale(scale, scale);
    draw();
    pen.restore();
  };
  pen.lineCap = pen.lineJoin = "round";
  pen.fillStyle = color("fundo");
  pen.fillRect(0, 0, SIZE, SIZE);

  at(MARGIN - 2, 75, 2.1, () => {
    pen.fillStyle = pen.strokeStyle = color("texto");
    pen.lineWidth = 1.4;
    const mark = new Path2D("M8.8 9L14.3 13.5A7.5 7.5 0 1 1 14.3 4.5Z");
    pen.fill(mark);
    pen.stroke(mark);
    pen.strokeStyle = color("destaque");
    pen.lineWidth = 2;
    pen.stroke(new Path2D("M13 9.8L15.3 7.4L17.3 9.5L21.5 4"));
  });
  pen.letterSpacing = "-0.8px";
  text("Coolhead", 124, 108, font(600, 38), "texto");
  if (record) {
    pen.fillStyle = color(style.colorScheme === "light" ? "trilho" : "selecao");
    pen.beginPath();
    pen.roundRect(815, 64, 201, 60, 30);
    pen.fill();
    at(840, 80, 0.28, () => {
      pen.fillStyle = pen.strokeStyle = color("destaque");
      pen.lineWidth = 9;
      const shape = new Path2D("M53 50L85.14 76.48A44 44 0 1 1 85.14 23.52Z");
      pen.fill(shape);
      pen.stroke(shape);
    });
    text("Recorde", 883, 104, font(600, 28), "texto");
  }

  const ring = portrait(result.worst, RING.size);
  if (ring) {
    at(RING.x - RING.size / 2, RING.y - RING.size / 2, RING.size / 100, () => {
      pen.lineWidth = ring.stroke;
      pen.strokeStyle = color("destaque");
      pen.stroke(new Path2D(ring.normal));
      pen.strokeStyle = color("texto");
      pen.stroke(new Path2D(ring.slow));
    });
  }
  const main = headline(result);
  pen.letterSpacing = "-6px";
  pen.font = font(300, 132);
  pen.fillStyle = color("texto");
  pen.textAlign = "center";
  pen.fillText(main.text, RING.x - 3, RING.y + 46);

  pen.letterSpacing = "-1px";
  text(deviceName(result.part, result.pc, result.device), MARGIN, 965, font(600, 44), "texto");
  pen.letterSpacing = "0px";
  const date = when(result.id, new Date(0)).replace(/^hoje.*/, "");
  text(`Teste da placa de vídeo, 1920x1080, ${date}`, MARGIN, 1008, font(400, 26), "apoio");
  text(`${main.text} FPS de média`, SIZE - MARGIN, 968, font(500, 26), "texto", true);
  if (result.part === "gpu" && result.low_1pct_fps != null) {
    const low = Math.round(result.low_1pct_fps);
    text(`1% mais lento: ${low} FPS`, SIZE - MARGIN, 1008, font(400, 26), "apoio", true);
  }
  return canvas;
}
