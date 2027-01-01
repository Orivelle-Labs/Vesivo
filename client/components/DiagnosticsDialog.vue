<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { DiagnosticMethods, DiagnosticRecord, DiagnosticSettings, DiagnosticView, ProductReply } from '../../shared/ipc';
import { useClientStore } from '../stores/client';
import Modal from './Modal.vue';
import Toggle from './Toggle.vue';
import Icon from './Icon.vue';
import ChoiceMenu from './ChoiceMenu.vue';
import plane from '../assets/connection-plane.svg';

const props = defineProps<{target?:string}>();
const emit = defineEmits<{close:[]}>();
const client = useClientStore();
type Page = 'history'|'share'|'config'|'clear';
const page = ref<Page>('history');
const title = computed(() => ({history:'诊断日志',share:'预览诊断摘要',config:'日志设置',clear:'清空诊断日志？'})[page.value]);
const source = ref<'history'|'config'>('history');
const view = shallowRef<DiagnosticView>();
const busy = ref(false), problem = ref(''), feedback = ref('');
const selected = ref(props.target), expanded = ref(false);
const filter = ref('全部功能'), errorsOnly = ref(false);
const modules = {
  '飞书连接':{kind:'feishu',icon:'plane'},'记忆':{kind:'memory',icon:'brain'},'学习':{kind:'learn',icon:'openbook'},
  '任务':{kind:'task',icon:'tasks'},'关注':{kind:'focus',icon:'messages'},
} satisfies Record<DiagnosticRecord['module'],{kind:string;icon:string}>;
const moduleOptions = ['全部功能',...Object.keys(modules)].map(value => ({value,label:value}));
const retentionOptions = ([1,3,7] as const).map(value => ({value,label:'保留 '+value+' 天'}));
const history = computed(() => (view.value?.records ?? []).filter(r =>
  (filter.value==='全部功能' || r.module===filter.value) && (!errorsOnly.value || r.warn)));
const active = computed(() => history.value.find(r=>r.id===selected.value));
const scoped = computed(() => filter.value!=='全部功能' || errorsOnly.value);
const missingRecord = '本次诊断已清理或不可用。';
const pane = ref<HTMLElement>(), rail = ref<HTMLElement>();
let mounted = true, timer: ReturnType<typeof setTimeout> | undefined;
onBeforeUnmount(() => {mounted=false;clearTimeout(timer);});
function choose(row?: DiagnosticRecord) {
  selected.value=row?.id;
  expanded.value=false;
  problem.value='';
}
watch([filter, errorsOnly], () => {
  choose(active.value ?? history.value[0]);
  nextTick(()=>rail.value?.querySelector('[aria-pressed="true"]')?.scrollIntoView({block:'nearest'}));
});
watch(expanded, async open => {
  if (open) {await nextTick();pane.value?.querySelector('.extra')?.scrollIntoView({block:'nearest'});}
});
function resetFilter(){
  filter.value='全部功能';errorsOnly.value=false;
  choose(view.value?.records[0]);
}
function dayLabel(date:string) {
  const d=new Date(client.now);
  for (const label of ['今天','昨天']) {
    if ([d.getFullYear(),String(d.getMonth()+1).padStart(2,'0'),String(d.getDate()).padStart(2,'0')].join('-')===date) return label;
    d.setDate(d.getDate()-1);
  }
  return date;
}
function go(to:Page) {
  if (busy.value) return;
  if (to==='clear') source.value=page.value==='config'?'config':'history';
  feedback.value='';
  problem.value=to==='history' && selected.value && !active.value ? missingRecord : '';
  page.value=to;
  nextTick(()=>pane.value?.focus({preventScroll:true}));
}
function close() {
  if (page.value==='clear') go(source.value);
  else emit('close');
}
function notice(message:string) {
  clearTimeout(timer);
  feedback.value=message;
  timer=setTimeout(()=>{feedback.value='';},3500);
}
function refreshMissingLinks(data:DiagnosticView) {
  // Retention and explicit clearing can remove a link without changing
  // business data. The worker owns the updated snapshot and failure reason.
  const snapshot=client.snapshot;
  if (!snapshot || data.unavailable) return;
  const ids=new Set(data.records.map(r=>r.id));
  const missing=(id?:string)=>!!id && !ids.has(id);
  if (missing(snapshot.connection.diagnosticId) || snapshot.agent.focus?.rules.some(r=>missing(r.failure?.diagnosticId))) {
    void client.refresh();
  }
}
// The worker projects records from fixed fields. Neither raw application
// state nor unsanitized error text is copied or passed to a file chooser.
async function request<M extends keyof DiagnosticMethods>(method:M,params:DiagnosticMethods[M]){
  if (busy.value) return;
  busy.value=true;problem.value=feedback.value='';
  try {
    const requestId=crypto.randomUUID();
    const reply=await invoke<ProductReply>('vesivo_call',{request:{requestId,method,params}});
    if (!mounted) return;
    if (reply.requestId!==requestId) throw Error();
    if (!reply.ok) {
      problem.value=reply.error.kind==='conflict'?'记录或设置已更新，请重新打开日志核对。'
        :method==='diagnostics.export'?'摘要未保存。请使用新的 .txt 文件名，或复制摘要。'
        :'本机日志暂时不可用，请稍后重试。';
      return;
    }
    if (method==='diagnostics.export') {
      if ((reply.data as {saved:boolean}).saved) notice('诊断摘要已保存。');
      return;
    }
    const data=reply.data as DiagnosticView;
    if (!Array.isArray(data?.records)) throw Error();
    view.value=data;
    refreshMissingLinks(data);
    if (method==='diagnostics.clear') {
      resetFilter();page.value=source.value;
      notice('诊断日志已清空。');
    } else if (selected.value && !active.value) {
      if (page.value==='history') problem.value=missingRecord;
    } else if (!active.value) choose(history.value[0]);
    await nextTick();
    rail.value?.querySelector('[aria-pressed="true"]')?.scrollIntoView({block:'nearest'});
  } catch {
    if (mounted) problem.value='暂时无法完成本次操作，请稍后重试。';
  } finally { busy.value=false; }
}
onMounted(()=>{void request('diagnostics.list',{});});
function configure(changes:Partial<DiagnosticSettings>) {
  if (view.value?.settings) void request('diagnostics.configure',{version:view.value.version,...view.value.settings,...changes});
}
async function copy() {
  const row=active.value;
  if (!row || busy.value) return;
  problem.value=feedback.value='';
  try {
    await navigator.clipboard.writeText(row.summary);
    if (mounted && page.value==='share') notice('已复制本次诊断摘要。');
  } catch {
    if (mounted && page.value==='share') problem.value=client.isWindows
      ? '无法自动复制，请选中上方摘要后按 Ctrl+C。'
      : '无法自动复制，请选中上方摘要后按 ⌘C。';
  }
}
</script>

<template>
  <Modal :open="true" surface :title="title" @update:open="!$event && close()">
    <div class="vd" :class="page" ref="pane" tabindex="-1">
      <header class="headrow" :data-tauri-drag-region="client.macDragRegion">
        <Icon v-if="page==='history'" name="activity"/>
        <button v-else-if="page!=='clear'" class="glyph back" aria-label="返回" :disabled="busy" @click="go('history')"><Icon name="back"/></button>
        <h2 aria-hidden="true">{{ title }}</h2>
        <span v-if="page==='history'||page==='config'" class="safe">
          <Icon name="lock"/>{{view?.unavailable?'仅本次查看':view?.settings?.enabled===false?'记录已暂停':'仅存本机'}}
          <template v-if="page==='history' && view?.settings?.enabled"> · 保留 {{view.settings.days}} 天</template>
        </span>
        <template v-if="page==='history'">
          <span class="hd-divide"/>
          <button class="glyph config-key" aria-label="日志设置" title="日志设置" :disabled="busy||!view?.settings" @click="go('config')"><Icon name="config"/></button>
        </template>
        <button v-if="page==='history'||page==='share'" class="glyph close" aria-label="关闭" @click="close"><Icon name="x"/></button>
      </header>
      <div v-if="problem && problem!==missingRecord" role="alert" class="problem">{{problem}}</div>
      <div v-if="page==='history'" class="split">
        <aside class="rail">
          <div class="picks">
            <ChoiceMenu label="按功能筛选" v-model="filter" :options="moduleOptions"/>
            <label class="errors-only"><input type="checkbox" v-model="errorsOnly"/> 仅看异常</label>
          </div>
          <div class="history-list" ref="rail">
            <template v-for="(r,i) in history" :key="r.id">
              <h3 v-if="r.date!==history[i-1]?.date">{{dayLabel(r.date)}}</h3>
              <button class="event" :aria-pressed="selected===r.id" @click="choose(r)">
                <span class="kind" :class="modules[r.module].kind">
                  <img v-if="r.module==='飞书连接'" :src="plane" alt=""/><Icon v-else :name="modules[r.module].icon"/>
                </span>
                <span class="event-data">
                  <span class="eyebrow"><span class="event-name">{{r.task}}</span><time>{{r.at}}</time></span>
                  <span class="event-desc" :class="r.warn?'warn':'good'"><i class="bead"/>{{r.result}}</span>
                </span>
              </button>
            </template>
          </div>
          <div class="railfoot">
            <span>共 {{history.length}} 条记录</span>
            <button :disabled="!view?.settings || !view.records.length" @click="go('clear')"><Icon name="trash"/>清空日志</button>
          </div>
        </aside>
        <article v-if="active" class="record" :key="active.id">
          <div class="record-body">
            <div class="title-line">
              <h2>{{active.title}}</h2><span class="record-id">本机编号 <code>{{active.number}}</code></span>
            </div>
            <div class="meta">{{active.date}} {{active.at}} <i class="bar"/>用时 {{active.cost}}</div>
            <div class="statusbox" :class="{good:!active.warn}">
              <Icon :name="active.warn?'info':'check'"/>
              <div><b>{{active.lead}}</b><p>{{active.text}}</p>
                <p v-if="active.temporary">此摘要仅供本次查看，未保存到本机日志。</p>
              </div>
            </div>
            <h3 class="line-title">处理过程<small>本机时间 · {{active.zone}}</small></h3>
            <ol class="trail">
              <li v-for="([at,name,desc,status],i) in active.trail" :key="i" class="stage" :class="status">
                <time>{{at}}</time>
                <span class="point" aria-hidden="true"><template v-if="status==='warn'">!</template><Icon v-else :name="status==='ok'?'check':'mini'"/></span>
                <b>{{name}}</b><span class="comment">{{desc}}</span>
              </li>
            </ol>
            <div class="extra">
              <button :aria-expanded="expanded" aria-controls="diagnostic-fields" @click="expanded=!expanded"><Icon name="right"/>技术信息<code>{{active.code}}</code></button>
              <dl v-show="expanded" id="diagnostic-fields">
                <template v-for="[label,value] in active.fields" :key="label"><dt>{{label}}</dt><dd>{{value}}</dd></template>
              </dl>
            </div>
          </div>
          <footer class="footrow"><span class="caption"><Icon name="shieldcheck"/>不记录聊天正文或登录凭据</span>
            <button class="cta" @click="go('share')"><Icon name="document"/>预览诊断摘要</button>
          </footer>
        </article>
        <div v-else class="empty-pane">
          <Icon name="document"/>
          <p v-if="busy" role="status">正在读取诊断记录…</p>
          <button v-else-if="!view" class="soft" @click="request('diagnostics.list',{})">重新读取</button>
          <template v-else-if="problem===missingRecord">
            <p role="status">{{problem}}</p>
            <button v-if="view.records.length" class="soft" @click="resetFilter">显示全部记录</button>
          </template>
          <template v-else-if="scoped || history.length">
            <p>{{scoped?'当前筛选下没有记录。':'请选择一条记录。'}}</p>
            <button class="soft" @click="resetFilter">显示全部记录</button>
          </template>
          <p v-else>{{view.settings?.enabled?'暂无诊断记录':'记录已暂停'}}</p>
        </div>
      </div>
      <template v-else-if="page==='share' && active">
        <div class="sharemain">
          <p>只包含本次操作。请先核对以下内容，再决定是否提供给支持人员。</p>
          <div class="panel">
            <div class="panel-top"><Icon name="document"/>Vesivo-{{active.number}}.txt<small>纯文本 · 1 条记录</small></div>
            <pre tabindex="0">{{active.summary}}</pre>
          </div>
          <div class="private"><Icon name="shieldcheck"/>不含账号标识、聊天正文、授权链接、验证码或密钥。</div>
        </div>
        <footer class="footrow">
          <span class="caption" role="status"><Icon :name="feedback?'check':'lock'"/>{{feedback||'不会自动发送'}}</span>
          <button class="soft" :disabled="busy" @click="copy"><Icon name="copy"/>复制摘要</button>
          <button class="cta" :disabled="busy" @click="request('diagnostics.export',{id:active.id,confirm:true})"><Icon name="download"/>存为文件</button>
        </footer>
      </template>
      <template v-else-if="page==='config' && view?.settings">
        <div class="adjust">
          <div class="cfg-row">
            <div><b>记录诊断日志</b><p>记录关键步骤和结果，用于排查异常。关闭后停止新增，已有记录按保留期限清理。</p></div>
            <Toggle label="记录诊断日志" :disabled="busy" :model-value="view.settings.enabled" @update:model-value="configure({enabled:$event})" />
          </div>
          <div class="cfg-row">
            <div><b>自动清理</b><p>最多保留 500 条或 2 MB，超出时先清理最早的记录。</p></div>
            <ChoiceMenu label="保留期限" :disabled="busy" :model-value="view.settings.days" :options="retentionOptions" @update:model-value="configure({days:$event})"/>
          </div>
          <div class="cfg-row">
            <div><b>清空诊断日志</b><p>保留聊天、记忆、任务和操作账本。</p></div>
            <button class="soft danger" :disabled="busy" @click="go('clear')">清空日志</button>
          </div>
        </div>
        <footer class="footrow"><button class="cta" :disabled="busy" @click="go('history')">完成</button></footer>
      </template>
      <template v-else-if="page==='clear' && view?.settings">
        <p class="tip">将清除这台 Mac 上所有账号的诊断日志，包括筛选后未显示的记录。已导出的文件、聊天和操作账本不受影响。</p>
        <footer class="footrow">
          <button class="soft" :disabled="busy" @click="go(source)">取消</button>
          <button class="cta danger" :disabled="busy" @click="request('diagnostics.clear',{version:view.version,confirm:true})">清空全部记录</button>
        </footer>
      </template>
      <div v-if="feedback && page!=='share'" class="toast" role="status">{{feedback}}</div>
    </div>
  </Modal>
</template>
