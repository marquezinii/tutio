/** A name and the space over it, under a poster (PosterCard). */
const NAME = 29.5;

/** How many posters fit in a `.poster-grid`, which its own CSS decides (`use:grid.watch` on it). */
export class PosterGrid {
  columns = $state(0);
  /** Rows a window shows. */
  #rows = $state(0);

  watch = (node: HTMLElement) => {
    const measure = () => {
      const style = getComputedStyle(node);
      const columns = style.gridTemplateColumns.split(" ");
      this.columns = columns.length;
      this.#rows = Math.ceil(innerHeight / (parseFloat(columns[0]) * 1.5 + NAME + parseFloat(style.rowGap))) || 0;
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(node);
    return { destroy: () => ro.disconnect() };
  };

  /** Placeholders while nothing is known yet: the window full. */
  get screenful(): number {
    return this.columns * Math.max(3, this.#rows);
  }
  /** While more come after `n` posters: their last row is filled, and one more follows. */
  after(n: number): number {
    return this.columns ? ((this.columns - (n % this.columns)) % this.columns) + this.columns : 0;
  }
  /** As many of `n` posters as fill whole rows; all of them when there are few, under two rows. */
  whole(n: number): number {
    return this.columns && n >= 2 * this.columns ? n - (n % this.columns) : n;
  }
}
