/** Seasonal decoration stays in the shell; plugin surfaces and input are untouched. */
export class WinterSnow {
  private layer: HTMLDivElement;
  private motion = matchMedia('(prefers-reduced-motion: reduce)');
  private enabled = false;
  private visible = true;
  private disposed = false;
  constructor(root: HTMLElement) {
    this.layer = document.createElement('div');
    this.layer.className = 'winter-snow';
    this.layer.setAttribute('aria-hidden', 'true');
    this.layer.hidden = true;
    root.append(this.layer);
    document.addEventListener('visibilitychange', this.update);
    this.motion.addEventListener('change', this.update);
  }
  configure(enabled: boolean, visible: boolean) {
    this.enabled = enabled;
    this.visible = visible;
    this.update();
  }
  private update = () => {
    const month = new Date().getMonth();
    const active = !this.disposed && this.enabled && this.visible && !document.hidden && (month >= 10 || month <= 1);
    this.layer.hidden = !active;
    this.layer.classList.toggle('is-still', this.motion.matches);
    if (!active) { this.layer.replaceChildren(); return; }
    if (this.layer.childElementCount) return;
    // Fixed seeds keep the snowfall sparse and stable through snapshot refreshes.
    const flakes = Array.from({length: 32}, (_, i) => `<i style="--snow-x:${(i * 37.7) % 100}%;--snow-size:${1 + i % 4 * .45}px;--snow-duration:${10 + i % 9}s;--snow-delay:-${i * 1.73 % 18}s;--snow-drift:${12 + i % 5 * 8}px;--snow-opacity:${.28 + i % 5 * .1}"></i>`).join('');
    const edge = Array.from({length: 361}, (_, i) => `${i ? 'L' : 'M'}${i * 4},${(3 + Math.sin(i * .37) * 1.05 + Math.sin(i * 1.7) * .55).toFixed(2)}`).join(' ');
    this.layer.innerHTML = `${flakes}<svg class="winter-snow-edge" viewBox="0 0 1440 7" preserveAspectRatio="none"><path d="${edge} L1440,7 L0,7 Z"/></svg>`;
  };
  dispose() {
    this.disposed = true;
    document.removeEventListener('visibilitychange', this.update);
    this.motion.removeEventListener('change', this.update);
    this.layer.remove();
  }
}
