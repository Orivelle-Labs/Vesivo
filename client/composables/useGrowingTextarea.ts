import { ref, watch, type Ref } from 'vue';

export function useGrowingTextarea(enabled: Ref<boolean>, maxRows: number) {
  const editor = ref<HTMLTextAreaElement>();
  watch(() => enabled.value ? editor.value : undefined, (el, _, cleanup) => {
    if (!el) return;
    // Measure a copy so typing never resets an in-progress height transition or the caret.
    const probe = el.cloneNode(false) as HTMLTextAreaElement;
    probe.removeAttribute('placeholder');
    probe.setAttribute('aria-hidden', 'true');
    probe.tabIndex = -1;
    probe.style.cssText = 'position:fixed;top:0;left:0;visibility:hidden;overflow:hidden;height:0;transition:none';
    function fit() {
      if (!el?.clientWidth || !el.parentElement) return;
      const style = getComputedStyle(el);
      const line = parseFloat(style.lineHeight);
      const padding = parseFloat(style.paddingTop) + parseFloat(style.paddingBottom);
      probe.style.width = style.width;
      probe.value = el.value;
      el.parentElement.append(probe);
      const rows = Math.max(1, Math.round((probe.scrollHeight - padding) / line));
      probe.remove();
      el.style.height = Math.ceil(Math.min(maxRows, rows) * line + padding) + 'px';
      el.style.overflowY = rows > maxRows ? 'auto' : 'hidden';
    }
    // A newline can scroll the caret into view after input, before the first transition frame.
    const keepTop = () => {
      if (el.style.overflowY === 'hidden' && el.scrollTop) el.scrollTop = 0;
    };
    fit();
    el.addEventListener('input', fit);
    el.addEventListener('scroll', keepTop);
    const observer = new ResizeObserver(() => {
      if (getComputedStyle(el).width !== probe.style.width) fit();
    });
    observer.observe(el);
    cleanup(() => {
      observer.disconnect();
      el.removeEventListener('input', fit);
      el.removeEventListener('scroll', keepTop);
      el.style.height = el.style.overflowY = '';
    });
  }, {flush:'post'});
  return editor;
}
