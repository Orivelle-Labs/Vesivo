<script setup lang="ts" generic="T extends string | number">
import { computed, nextTick, onBeforeUnmount, ref, useId, watch } from 'vue';
import Icon from './Icon.vue';

const props = defineProps<{
  id?: string;
  modelValue: T;
  label: string;
  options: ReadonlyArray<{ value:T; label:string; detail?:string }>;
  disabled?: boolean;
  placeholder?: string;
  displayLabel?: string;
  search?: string;
  loading?: boolean;
  popup?: { minWidth:number; rowHeight:number; align?:'start'|'end'; preferAbove?:boolean };
  icon?: 'model' | 'messages' | 'send' | 'sliders';
}>();
const emit = defineEmits<{ 'update:modelValue':[value:T]; open:[] }>();
const uid = useId();
const listId = 'vs-list-' + uid;
const root = ref<HTMLElement>(), trigger = ref<HTMLButtonElement>(), panel = ref<HTMLElement>(), searchBox = ref<HTMLInputElement>();
const opened = ref(false), query = ref(''), pointer = ref(-1);
const selected = computed(() => props.options.find(o=>o.value===props.modelValue)?.label);
const matches = computed(() => {
  const term = query.value.trim().toLowerCase();
  return term ? props.options.filter(o=>(o.label+' '+(o.detail??'')).toLowerCase().includes(term)) : props.options;
});
const activeId = computed(()=>opened.value && matches.value[pointer.value] ? listId+'-'+pointer.value : undefined);

// The native top layer keeps the panel outside scroll clipping while its DOM
// and keyboard focus stay inside the owning dialog.
function place() {
  const popup = panel.value, button = trigger.value;
  if (!popup || !button || !opened.value) return;
  const b = button.getBoundingClientRect();
  const frame = button.closest('.vs-dialog,.vs-content')?.getBoundingClientRect();
  if (frame && (b.bottom<frame.top || b.top>frame.bottom)) return close();
  const below = window.innerHeight-b.bottom-17, above = b.top-17;
  const inset = props.search ? 56 : 12;
  const rows = Math.max(1,Math.min(props.options.length,props.search?6:7));
  const desired = props.loading ? 76 : props.options.length ? inset+rows*(props.popup?.rowHeight ?? 35) : inset+60;
  const up = (props.popup?.preferAbove || below < desired) && above>below;
  const room = up ? above : below;
  const height = Math.min(room, desired);
  const width = Math.min(innerWidth-24,Math.max(b.width,props.popup?.minWidth ?? (props.search ? 260 : 142)));
  const left = props.popup?.align==='start' ? b.left : b.right-width;
  Object.assign(popup.style, {
    width:width+'px', maxHeight:height+'px',
    left:Math.max(12,Math.min(innerWidth-12-width,left))+'px',
    top:up?'auto':b.bottom+5+'px', bottom:up?innerHeight-b.top+5+'px':'auto',
  });
}
function reveal(){
  if(activeId.value)document.getElementById(activeId.value)?.scrollIntoView({block:'nearest'});
}
function reset(){
  pointer.value=query.value?0:Math.max(0,matches.value.findIndex(o=>o.value===props.modelValue));
  place();reveal();
}
function outside(e:Event){
  if(!root.value?.contains(e.target as Node))close();
}
function scroll(e:Event){
  if(!panel.value?.contains(e.target as Node))place();
}
function escape(e:KeyboardEvent){
  if(e.key==='Escape'&&!e.isComposing){e.preventDefault();e.stopPropagation();close(true);}
}
function close(restore=false){
  if(!opened.value)return;
  opened.value=false;
  panel.value?.hidePopover();
  window.removeEventListener('keydown',escape,true);
  window.removeEventListener('resize',place);
  document.removeEventListener('pointerdown',outside,true);
  document.removeEventListener('focusin',outside,true);
  document.removeEventListener('scroll',scroll,true);
  if(restore)trigger.value?.focus({preventScroll:true});
}
async function open(){
  if(props.disabled||opened.value)return;
  query.value='';opened.value=true;
  emit('open');await nextTick();
  if(!opened.value||!panel.value)return;
  panel.value.showPopover();reset();
  trigger.value?.focus({preventScroll:true});
  searchBox.value?.focus({preventScroll:true});
  window.addEventListener('keydown',escape,true);
  window.addEventListener('resize',place);
  document.addEventListener('pointerdown',outside,true);
  document.addEventListener('focusin',outside,true);
  document.addEventListener('scroll',scroll,true);
}
function select(index:number){
  const option=matches.value[index];
  if(!option||props.loading||props.disabled)return;
  close(true);emit('update:modelValue',option.value);
}
function keys(e:KeyboardEvent){
  if(e.isComposing)return;
  if(e.key==='Tab'){if(opened.value)close(true);return;}
  const arrow=e.key==='ArrowDown'||e.key==='ArrowUp';
  if(!arrow && e.key!=='Enter' && !(e.key===' ' && e.target===trigger.value))return;
  e.preventDefault();
  if(!opened.value){void open();return;}
  if(!arrow)return select(pointer.value);
  const n=matches.value.length;
  if(n){pointer.value=(pointer.value+(e.key==='ArrowDown'?1:n-1))%n;void nextTick(reveal);}
}
watch(()=>props.loading, loading=>{
  if(opened.value&&!loading) searchBox.value?.focus({preventScroll:true});
},{flush:'post'});
watch(query,reset,{flush:'post'});
watch([()=>props.loading,()=>props.options.length,()=>props.modelValue],()=>{if(opened.value)reset();},{flush:'post'});
watch(()=>props.disabled,value=>{if(value)close();});
onBeforeUnmount(()=>close());
</script>
<template>
  <div ref="root" class="vs-choice" @keydown="keys">
    <button ref="trigger" :id="id" type="button" class="choose" role="combobox" :aria-label="label"
      :aria-expanded="opened" aria-haspopup="listbox" :aria-controls="opened?listId:undefined"
      :aria-activedescendant="activeId" :disabled="disabled" @click="opened?close(true):open()">
      <slot name="trigger">
        <Icon v-if="icon" :name="icon==='model' && modelValue==='' && selected ? 'follow' : icon"/><span :class="{muted:!selected&&!modelValue}">{{selected || displayLabel || (icon==='model' ? placeholder : modelValue || placeholder)}}</span>
      </slot>
      <Icon name="down"/>
    </button>
    <div v-if="opened" ref="panel" popover="manual" class="vs-choice-popup">
      <div v-if="search&&!loading" class="finder"><Icon name="search"/><input ref="searchBox" v-model="query" :placeholder="search" :aria-label="search"
        autocomplete="off" :aria-controls="listId" :aria-activedescendant="activeId"/></div>
      <div :id="listId" class="choices" role="listbox" :aria-label="label">
        <div v-if="loading" class="wait" role="status"><Icon name="refresh"/>正在获取模型…</div>
        <div v-else-if="!matches.length" class="none">没有匹配结果</div>
        <template v-else>
          <button v-for="(option,index) in matches" :id="listId+'-'+index" :key="option.value" type="button" role="option" tabindex="-1"
            :aria-selected="modelValue===option.value" :class="{highlight:pointer===index}" :title="option.detail || option.label"
            @pointermove="pointer=index" @mousedown.prevent @click="select(index)">
            <slot name="option" :option="option" :index="index">
              <Icon v-if="icon==='model'||icon==='messages'" :name="icon==='model' && option.value==='' ? 'follow' : icon"/><span>{{option.label}}<small v-if="option.detail"> · {{option.detail}}</small></span>
            </slot>
            <Icon v-if="option.value===modelValue" name="check" class="tick"/>
          </button>
        </template>
      </div>
    </div>
  </div>
</template>
