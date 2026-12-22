import { ref, watch, type WatchSource } from 'vue';

/** Follow the actual link or tab, including changes to badge width and wrapping. */
export function useSelectionIndicator(selected: WatchSource) {
  const container = ref<HTMLElement>();
  function align() {
    const host = container.value;
    const item = host?.querySelector<HTMLElement>('[aria-current="page"],[aria-pressed="true"]');
    if (!host || !item) return;
    host.style.setProperty('--item-x', item.offsetLeft + 'px');
    host.style.setProperty('--item-y', item.offsetTop + 'px');
    host.style.setProperty('--item-width', item.offsetWidth + 'px');
    host.style.setProperty('--item-height', item.offsetHeight + 'px');
    host.dataset.indicator = '';
  }
  watch(selected, align, {flush:'post'});
  watch(container, (host, _, cleanup) => {
    if (!host) return;
    align();
    const observer = new ResizeObserver(align);
    observer.observe(host);
    host.querySelectorAll('.vs-nav-item,[aria-pressed]').forEach(item => observer.observe(item));
    cleanup(() => observer.disconnect());
  }, {flush:'post'});
  return container;
}
