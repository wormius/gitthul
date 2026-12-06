/** Initial proportions only: SplitPane still restores and owns the user's sizing. */
export function initialWorkingRatios(windowWidth: number): { refs: number; details: number } {
  const width = Number.isFinite(windowWidth) && windowWidth > 0 ? windowWidth : 1280;
  const refsWidth = Math.min(320, Math.max(200, width * 0.18));
  const remaining = Math.max(1, width - refsWidth);
  const detailsWidth = Math.min(420, Math.max(280, remaining * 0.28));

  return {
    refs: Math.min(0.4, refsWidth / width),
    details: Math.max(0.4, 1 - detailsWidth / remaining),
  };
}
