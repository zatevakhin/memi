import type { Measure, PlacedLabel } from './mapLabels';

/** The label fonts of design D6, shared by the stylesheet (`.map-label`) and the text measurer. */
const labelFont = (level: number) => level === 0 ? '600 14px system-ui' : '400 12px system-ui';

let measuring: CanvasRenderingContext2D | null | undefined;
/** The width in CSS pixels of a name in the font of its level. */
export const measureLabel: Measure = (text, level) => {
  measuring ??= document.createElement('canvas').getContext('2d');
  if (!measuring) return text.length * 7;
  measuring.font = labelFont(level);
  return measuring.measureText(text).width;
};

/** Flat text over the canvas at the placed positions: real page text that never takes pointer events. */
export function MapLabels({ labels }: { labels: PlacedLabel[] }) {
  return <ul className="map-labels" aria-label="Cluster labels">
    {labels.map((label) => <li key={label.id} className="map-label" data-level={label.level} data-cluster={label.id}
      style={{ left: label.x, top: label.y }}>{label.text}</li>)}
  </ul>;
}
