import { geometry, nearestPoint, type ChartPoint, type History } from './intraday';

export function beijingIso(timestamp: number) {
  return new Date(timestamp + 8 * 60 * 60_000).toISOString();
}

export function chart(figure: HTMLElement) {
  const svg = figure.querySelector('svg')!;
  const path = svg.querySelector('.plot-trace')!;
  const baseline = svg.querySelector('.plot-baseline')!;
  const marks = svg.querySelector('.plot-isolated')!;
  const end = svg.querySelector('.plot-end')!;
  const hover = svg.querySelector('.plot-hover')!;
  const caption = figure.querySelector('.plot-note')!;
  const date = figure.querySelector('.plot-date')!;
  const tooltip = figure.querySelector('output')!;
  const formatter = new Intl.NumberFormat('zh-CN', { useGrouping: false, minimumFractionDigits: 2, maximumFractionDigits: 2 });
  let drawn: History | undefined;
  let unit = '';
  let coordinates: ChartPoint[] = [];
  let active = -1;

  function circle(point: ChartPoint, node: Element) {
    node.setAttribute('cx', String(point.x));
    node.setAttribute('cy', String(point.y));
  }

  function inspect(i: number) {
    const point = coordinates[i];
    active = i;
    tooltip.hidden = !point;
    hover.toggleAttribute('hidden', !point || i === coordinates.length - 1);
    if (!point) return;
    circle(point, hover);
    const time = beijingIso(point.at);
    tooltip.textContent = `${time.slice(5, 10)} ${time.slice(11, 16)}  ${formatter.format(point.price)} ${unit}`;
  }

  svg.addEventListener('pointermove', (event) => {
    const bounds = svg.getBoundingClientRect();
    inspect(nearestPoint(coordinates, (event.clientX - bounds.left) * 230 / bounds.width));
  });
  svg.addEventListener('pointerleave', () => { inspect(-1); });
  svg.addEventListener('focus', () => { inspect(coordinates.length - 1); });
  svg.addEventListener('blur', () => { inspect(-1); });
  svg.addEventListener('keydown', (event) => {
    if (!coordinates.length || (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight')) return;
    event.preventDefault();
    inspect(Math.max(0, Math.min(coordinates.length - 1, active + (event.key === 'ArrowLeft' ? -1 : 1))));
  });

  return function paint(history: History | undefined, label: string, priceUnit: string, detail: string, baseLabel: string) {
    if (caption.textContent !== label) caption.textContent = label;
    const day = history?.tradeDate ?? '';
    if (date.textContent !== day) date.textContent = day;
    const baselineNote = history && history.baseline !== null
      ? `；${baseLabel} ${formatter.format(history.baseline)} ${priceUnit}${history.baselineDate ? `（${history.baselineDate}）` : ''}`
      : history ? `；未取得${baseLabel}，不画基准线` : '';
    figure.title = `${detail}${baselineNote}`;
    svg.setAttribute('aria-label', `${label}${baselineNote}；可用左右方向键查看时间和价格`);
    if (drawn === history && unit === priceUnit) return;
    drawn = history;
    unit = priceUnit;
    const geo = history ? geometry(history) : undefined;
    coordinates = geo?.points ?? [];
    svg.tabIndex = coordinates.length ? 0 : -1;
    path.setAttribute('d', geo?.path ?? '');
    baseline.toggleAttribute('hidden', geo?.baselineY == null);
    if (geo?.baselineY != null) {
      baseline.setAttribute('x1', '6');
      baseline.setAttribute('x2', '224');
      baseline.setAttribute('y1', String(geo.baselineY));
      baseline.setAttribute('y2', String(geo.baselineY));
    }
    const isolated = geo?.isolated.map(point => {
      const dot = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
      circle(point, dot);
      dot.setAttribute('r', '1.75');
      return dot;
    }) ?? [];
    marks.replaceChildren(...isolated);
    const last = coordinates.at(-1);
    end.toggleAttribute('hidden', !last);
    if (last) circle(last, end);
    inspect(active >= 0 ? Math.min(active, coordinates.length - 1) : -1);
  };
}
