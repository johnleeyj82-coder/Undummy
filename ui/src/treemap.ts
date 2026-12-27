export type Box<T> = { item: T; x: number; y: number; w: number; h: number };

/** 넓이가 크기에 비례하는 칸을 정사각형에 가깝게 배치한다. */
export function treemap<T extends { size: number }>(items: T[], x: number, y: number, w: number, h: number): Box<T>[] {
  const list = items.filter((i) => i.size > 0).sort((a, b) => b.size - a.size);
  const total = list.reduce((n, i) => n + i.size, 0);
  const out: Box<T>[] = [];
  if (!total || w <= 0 || h <= 0) return out;
  const k = (w * h) / total;
  let i = 0;
  while (i < list.length) {
    const side = Math.min(w, h);
    let sum = 0, n = 0, worst = Infinity;
    while (i + n < list.length) {
      const next = sum + list[i + n].size * k;
      const big = list[i].size * k, small = list[i + n].size * k;
      const ratio = Math.max((side * side * big) / (next * next), (next * next) / (side * side * small));
      if (ratio > worst) break;
      worst = ratio; sum = next; n++;
    }
    const thick = sum / side;
    let at = 0;
    for (const item of list.slice(i, i + n)) {
      const len = (item.size * k) / thick;
      out.push(w >= h ? { item, x, y: y + at, w: thick, h: len } : { item, x: x + at, y, w: len, h: thick });
      at += len;
    }
    if (w >= h) { x += thick; w -= thick; } else { y += thick; h -= thick; }
    i += n;
  }
  return out;
}
