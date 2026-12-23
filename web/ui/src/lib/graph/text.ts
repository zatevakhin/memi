/** Widths of text in the picture, where nothing wraps by itself. */
let context: CanvasRenderingContext2D | null | undefined;
let family = '';

export function widthOf(text: string, size: number, weight = 400) {
  if (context === undefined) {
    context = document.createElement('canvas').getContext('2d');
    family = getComputedStyle(document.body).fontFamily;
  }
  if (!context) return text.length * size * 0.6;
  context.font = `${weight} ${size}px ${family}`;
  return context.measureText(text).width;
}

export function fitText(text: string, room: number, size: number, weight = 400) {
  if (widthOf(text, size, weight) <= room) return text;
  const characters = Array.from(text.slice(0, 200));
  let [low, high] = [0, characters.length];
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (widthOf(`${characters.slice(0, middle).join('').trimEnd()}\u2026`, size, weight) <= room) low = middle; else high = middle - 1;
  }
  return `${characters.slice(0, low).join('').trimEnd()}\u2026`;
}
