export interface Theme {
  background: string;
  casing: string;
  monoFill: string;
  labelColor: string;
  /** Route color from a lineage seed in [0, 1): fresh at each graft, inherited
   *  across the splits that later extend it. */
  roadColor(colorSeed: number): string;
}

export const darkTheme: Theme = {
  background: "#10141a",
  casing: "#05070a",
  monoFill: "#9aa7b5",
  labelColor: "#c8d0da",
  roadColor(colorSeed: number): string {
    const hue = Math.round(((colorSeed % 1) + 1) % 1 * 360);
    return `hsl(${hue} 62% 58%)`;
  },
};
