// SVG is left out: it can carry scripts.
const IMAGE = /\.(png|jpe?g|gif|webp)$/i;
const TEXT = /\.(txt|md|csv|json|ya?ml|toml|log|sql|go|rs|ts|tsx|js|jsx|css|html|py|sh)$/i;
export const TEXT_LIMIT = 200_000;

export const isImage = (name: string) => IMAGE.test(name);
export const isPicture = (name: string, kind?: string) => kind !== 'folder' && IMAGE.test(name);

/** The words of a file that is shown as text; anything else has none. */
export async function contentOf(name: string, blob: Blob) {
  return TEXT.test(name) ? { text: await blob.slice(0, TEXT_LIMIT).text(), cut: blob.size > TEXT_LIMIT } : { text: undefined, cut: false };
}
