// Salva um arquivo onde a pessoa escolher. Nada sai do PC.
interface PickerWindow {
  showSaveFilePicker(options: object): Promise<FileSystemFileHandle>;
}

/** O dia para o nome do arquivo: "2026-12-27". */
export const fileDay = (ms: number) => {
  const date = new Date(ms);
  return [date.getFullYear(), date.getMonth() + 1, date.getDate()]
    .map((part) => String(part).padStart(2, "0"))
    .join("-");
};

/** Pede o lugar primeiro: o Windows só abre a janela logo depois do clique. */
export async function saveFile(
  name: string,
  type: { description: string; accept: Record<string, string[]> },
  content: () => Promise<Blob | ArrayBuffer>,
): Promise<void> {
  let file: FileSystemFileHandle;
  try {
    file = await (window as unknown as PickerWindow).showSaveFilePicker({
      suggestedName: name.replace(/[\\/:*?"<>|]/g, " "),
      types: [type],
    });
  } catch (error) {
    if (error instanceof DOMException && error.name === "AbortError") return;
    throw error;
  }
  const data = await content();
  const writer = await file.createWritable();
  await writer.write(data);
  await writer.close();
}
