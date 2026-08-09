export interface Theme {
  background: string;
  casing: string;
  spineFill: string;
  monoFill: string;
  labelColor: string;
  /** Categorical road hues, indexed by road, wrapping past 12. */
  roadColor(index: number, total: number): string;
}

export const darkTheme: Theme = {
  background: "#10141a",
  casing: "#05070a",
  spineFill: "#8a94a2",
  monoFill: "#9aa7b5",
  labelColor: "#c8d0da",
  roadColor(index: number, total: number): string {
    const hue = Math.round((360 * index) / Math.max(total, 1));
    return `hsl(${hue} 62% 58%)`;
  },
};
