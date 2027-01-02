<script setup lang="ts">
import { computed, inject, onMounted, ref, watch } from 'vue';
import type { UpcomingTask } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import { launchTime, launchDuration } from '../composables/useLaunch';
import { useTurnClickGuard } from '../composables/useTurnClickGuard';
import { type ConversationItem, issueThread, needsGlobalModelReview, progressLabel, reactionFor, reactionLabel, replyKind, reviewLabel, reviewIdentity, threadName, turnSize } from '../conversations';
import { timeLabel } from '../conversation-history';
import { dueLabel, learningStatus } from '../overview';
import { participationLabel, participationReview } from '../tasks';
import { replyBody } from '../agent';
import { memoryTypes, memoryText } from '../memory';
import MessageText from '../components/MessageText.vue';
import ConversationAvatar from '../components/ConversationAvatar.vue';
import ConversationReview from '../components/ConversationReview.vue';
import ModelReviewAction from '../components/ModelReviewAction.vue';
import IncomingTrend from '../components/IncomingTrend.vue';
import LakeBirds from '../components/LakeBirds.vue';
import OverviewControls from '../components/OverviewControls.vue';
import Modal from '../components/Modal.vue';
import Icon from '../components/Icon.vue';

const client = useClientStore();
// Snapshot once per mount so the normal page entrance cannot replay on handoff.
const landing = (inject(launchTime, undefined)?.value ?? launchDuration) < launchDuration;
const guardTurnClick = useTurnClickGuard();
const date = computed(() => new Date(client.now));
const greeting = computed(() => {
  const h = date.value.getHours();
  return h < 6 ? '夜深了' : h < 12 ? '上午好' : h < 14 ? '中午好' : h < 18 ? '下午好' : '晚上好';
});
const name = computed(() => client.snapshot?.connection.displayName);
const work = computed(() => client.snapshot?.agent.overview);
const tasks = computed(() => work.value?.upcoming ?? []);
const notes = computed(() => work.value?.notes.filter(m => !m.expiresAtMs || m.expiresAtMs > client.now) ?? []);
const schedule = computed(() => learningStatus(client.snapshot, client.now));
const chats = computed(() => new Map(client.snapshot?.chats.map(c => [c.chatId,c])));
const pending = computed(() => client.queue.all);
const conversations = computed(() => client.queue.conversations.map(r=>r.issues[0]));
const digest = computed(() => {
  if (!client.snapshot) return '正在读取本机状态…';
  if (!client.feishuReady) return client.connectionPrompt.note;
  const count = conversations.value.length, due = work.value?.dueToday ?? 0;
  return ([count && count+' 个会话待处理',due && due+' 项任务今天到期'].filter(Boolean).join('，') || '暂无待处理会话，今天没有到期任务')+'。';
});
const selected = ref(''), reviewKey = ref(''), completeId = ref(''), noteId = ref('');
const rows = computed(() => conversations.value.slice(0,4));
const expanded = computed(() => rows.value.find(r=>reviewIdentity(r)===selected.value) ?? rows.value[0]);
const reviewGlobal = computed(() => client.snapshot?.agent.enabled && !client.snapshot.runtime.paused && !client.snapshot.runtime.sleeping
  && expanded.value?.review?.recovery?.target!=='review-model' && needsGlobalModelReview(client.snapshot,client.now));
const noReply = computed(() => client.quickNoReply(expanded.value));
const review = computed(() => pending.value.find(r=>reviewIdentity(r)===reviewKey.value));
const task = computed(() => tasks.value.find(t=>t.taskId===completeId.value && !t.delegated && !participationReview(t)));
const note = computed(() => notes.value.find(n=>n.memoryId===noteId.value));
// Never transfer an open editor or a completion action to a replacement row.
watch(review, r => { if (!r) reviewKey.value=''; });
watch([() => client.conversationPanel, () => client.connectionOpen], ([panel,connection]) => {
  if (panel || connection) reviewKey.value='';
});
watch(task, t => { if (!t) completeId.value=''; });
watch(note, n => { if (!n) noteId.value=''; });
watch([() => client.feishuReady, () => client.snapshot?.connection.accountAlias], () => {
  reviewKey.value = selected.value = '';
});
function refreshDay() {
  const start = client.snapshot?.data.traffic?.days.at(-1)?.start;
  if (client.nativeAvailable && client.initialized && start && new Date(start).toDateString() !== date.value.toDateString())
    void client.refresh();
}
onMounted(refreshDay);
watch(() => date.value.toDateString(), refreshDay);

function chatName(id:string) { return id ? chats.value.get(id)?.name || '关联会话' : '手动创建'; }
function reviewName(row:ConversationItem) {
  const id=issueThread(row);
  return chatName(row.chatId)+(id ? ' · '+threadName(id) : '');
}
function reply(row:ConversationItem) { return (row.approval ?? row.heldDraft)?.toolName === 'messages_reply'; }
function incoming(row:ConversationItem) { return (row.approval ?? row.heldDraft)?.incoming || row.task?.incoming || row.summary; }
function sender(row:ConversationItem) {
  const chat = chats.value.get(row.chatId);
  const event = chat?.activity;
  const source = (row.approval ?? row.heldDraft)?.arguments.parentMessageId || row.task?.source.messageIds.at(-1);
  return chat?.chatType==='group' && event?.messageId && event.messageId===source ? event.senderName : undefined;
}
function prompt(row:ConversationItem) {
  const reaction = reactionFor(row);
  if (reaction) return reactionLabel(reaction.arguments.emojiType);
  if (reply(row)) return client.replyEdits[row.key]?.body ?? replyBody((row.approval ?? row.heldDraft)?.arguments.text);
  if (row.approval) return row.approval.reason;
  if (row.review?.kind==='human') return row.task?.humanHandling?.summary || row.summary;
  if (row.review?.kind === 'question') return client.decisionNotes[row.key] || row.summary;
  return row.summary;
}
// A leaving panel is still visible for a moment. Only the new one may act.
function disableProposal(panel:Element) {
  panel.setAttribute('inert','');
}
function showReview(row:ConversationItem) {
  if (expanded.value?.key === row.key) reviewKey.value=reviewIdentity(row);
  else selected.value=reviewIdentity(row);
}
function reviewAction(row:ConversationItem) {
  if (reactionFor(row)) return row.heldDraft ? '核对回应' : '审阅回应';
  if (row.heldDraft) return '核对草稿';
  if (row.approval) return reply(row) ? '审阅回复' : '审阅操作';
  if (row.review?.kind === 'progress') return '查看进度';
  if (row.review?.kind === 'question' && row.task?.questionKind === 'fact') return '补充信息';
  if (row.review?.kind === 'question' || row.review?.kind === 'check-reply') return '处理来信';
  return '查看详情';
}
function canComplete(t:UpcomingTask) {
  return !t.delegated && !participationReview(t) && !client.busyFor('task', t) && !['unknown','completed','cancelled'].includes(t.status);
}
function taskTiming(t:UpcomingTask) {
  if (t.delegated && t.status==='waiting_owner') return '待确认';
  if (t.delegated && t.status==='unknown') return '待核对';
  if (participationReview(t)) return t.participation==='progress'?'有新进展':'待确认';
  return dueLabel(t,client.now) || participationLabel(t) || (t.status==='unknown'?'待核对':'待跟进');
}
async function complete() {
  const t = task.value;
  if (!t || !canComplete(t)) return;
  if (await client.call('tasks.control',{taskId:t.taskId,action:'complete'})) {
    if (completeId.value===t.taskId) completeId.value='';
    client.notify('任务已完成。');
  }
}
</script>
<template>
  <div class="vo" :class="{ 'vo-landing': landing }">
    <header :data-tauri-drag-region="client.macDragRegion ?? ''">
      <div class="scene" aria-hidden="true"><LakeBirds /></div>
      <div class="hello">
        <div class="greeting" :data-tauri-drag-region="client.macDragRegion ?? ''">
          <h1 data-tauri-drag-region><template v-if="name"><span data-tauri-drag-region :title="name">{{name}}</span>，</template>{{greeting}}</h1>
          <div class="date">{{date.getMonth()+1}} 月 {{date.getDate()}} 日<span>星期{{'日一二三四五六'[date.getDay()]}}</span></div>
        </div>
        <p class="digest">{{digest}}
          <button v-if="reviewGlobal" class="reaction-access" aria-haspopup="dialog"
            @click="client.conversationPanel={kind:'review-model'}">审阅全局模型授权 <Icon name="chevron"/></button>
          <button v-if="client.missingFeishuPermissions.reactions" class="reaction-access" aria-haspopup="dialog"
            @click="client.connectionOpen=true">补充表情回应权限 <Icon name="chevron"/></button>
        </p>
        <OverviewControls/>
      </div>
    </header>
    <div class="panels">
      <section class="card inbox">
        <div class="hd">
          <h2>待处理会话 <span v-if="conversations.length">{{conversations.length}}</span></h2>
          <RouterLink class="more" to="/conversations">全部会话 <Icon name="chevron"/></RouterLink>
        </div>
        <div class="pending">
          <article v-for="r in rows" :key="reviewIdentity(r)" class="con" :class="{open:expanded?.key===r.key}">
            <button class="trigger" :aria-expanded="expanded?.key===r.key" @click="showReview(r)">
              <ConversationAvatar :seed="r.chatId" :group="chats.get(r.chatId)?.chatType==='group'" :size="38"/>
              <span class="copy">
                <strong><span>{{reviewName(r)}}</span>
                  <span v-if="chats.get(r.chatId)?.chatType==='group' && r.task && replyKind(r.task)==='inbox'" class="at">{{r.task.mentionsAll?'@所有人':'@我'}}</span>
                </strong>
                <span class="summary"><template v-if="sender(r)">{{sender(r)}}：</template><MessageText :text="incoming(r)" preview single-line/></span>
              </span>
              <span class="detail">
                <time v-if="r.time">{{timeLabel(r.time,true)}}</time>
                <span v-if="expanded?.key!==r.key" class="tag" :class="{ask:!reply(r)}">{{reviewLabel(r)}}</span>
              </span>
            </button>
            <Transition name="vo-fold" @before-leave="disableProposal">
              <div v-if="expanded?.key===r.key" class="proposal-fold">
                <div class="proposal-clip">
                  <div class="proposal">
                    <div>
                      <div class="cap">
                        <Icon :name="reply(r) || reactionFor(r) || progressLabel(r.task)?'spark':r.review?.kind==='owner' || r.review?.kind==='human'?'hand':'decision'"/>
                        {{reactionFor(r)?'建议表情回应':reply(r)?'回复草稿':reviewLabel(r)}}<template v-if="noReply && turnSize(r.task)>1"> · {{turnSize(r.task)}} 条消息</template>
                      </div>
                      <p :title="reactionFor(r) ? String(reactionFor(r)?.arguments.emojiType) : undefined">{{prompt(r)}}</p>
                    </div>
                    <div v-if="noReply" :key="r.key" class="no-reply-actions" @click.capture="guardTurnClick($event,r.key)">
                      <button class="more" @click="showReview(r)">查看详情</button>
                      <button class="btn primary" title="结束本轮处理，不发送消息" :disabled="client.reviewBusy(r)" @click="r===expanded && client.confirmNoReply(r)">
                        <Icon name="check"/>确认无需回复
                      </button>
                    </div>
                    <ModelReviewAction v-else-if="r.review?.recovery && r.review.recovery.target!=='overview'" class="btn" :item="r"/>
                    <button v-else class="btn primary" @click="showReview(r)">{{reviewAction(r)}}</button>
                  </div>
                </div>
              </div>
            </Transition>
          </article>
          <div v-if="!rows.length" class="empty">
            <Icon :name="client.feishuReady?'check':'messages'"/>{{client.feishuReady?'暂无待处理会话':'等待连接飞书'}}
          </div>
        </div>
      </section>
      <IncomingTrend/>
      <section class="card work">
        <div class="hd">
          <h2>近期任务</h2><RouterLink class="more" to="/tasks">全部任务 <Icon name="chevron"/></RouterLink>
        </div>
        <div class="upcoming">
          <div v-for="t in tasks" :key="t.taskId" class="job">
            <button v-if="!t.delegated && !participationReview(t)" class="todo" :aria-label="'完成'+t.title" :disabled="!canComplete(t)" @click="completeId=t.taskId"><i/></button>
            <RouterLink class="jobinfo" :class="{delegated:t.delegated,review:participationReview(t)}" :to="{name:'tasks',query:{task:t.taskId}}">
              <Icon v-if="t.delegated" name="spark"/><Icon v-else-if="participationReview(t)" name="decision"/>
              <div><strong>{{t.title}}</strong><small class="source">{{t.delegated && !t.chatId?'青雀委托':chatName(t.chatId)}}</small></div>
              <span :class="{today:taskTiming(t).startsWith('今天')}">{{taskTiming(t)}}</span>
            </RouterLink>
          </div>
          <div v-if="!tasks.length" class="empty"><Icon name="tasks"/>暂无待办任务</div>
        </div>
      </section>
      <section class="card study">
        <div class="hd">
          <h2>最近学习</h2><RouterLink class="more" to="/memory">查看记忆 <Icon name="chevron"/></RouterLink>
        </div>
        <div class="notes">
          <button v-for="n in notes" :key="n.memoryId" class="note" @click="noteId=n.memoryId">
            <span class="stamp"><Icon :name="memoryTypes[n.category].icon"/></span>
            <span><b>{{memoryTypes[n.category].label}}</b><span class="summary">{{memoryText(n)}}</span></span>
          </button>
          <div v-if="!notes.length" class="empty"><Icon name="book"/>暂无学习记录</div>
        </div>
        <div class="schedule-row">
          <RouterLink class="next" to="/memory"><Icon name="clock"/>{{schedule}}</RouterLink>
        </div>
      </section>
    </div>
  </div>
  <Modal v-if="review" :key="reviewKey" :open="true" :title="(reactionFor(review)?'审阅表情回应':reply(review)?'审阅回复':reviewLabel(review))+' · '+reviewName(review)"
    wide @update:open="reviewKey=''">
    <div class="vc vo-review" @click.capture="guardTurnClick($event,review.key)">
      <p v-if="!reactionFor(review)" class="vs-preserve-text"><template v-if="sender(review)">{{sender(review)}}：</template><MessageText :text="incoming(review)" preview/></p>
      <ConversationReview overview :key="client.reviewKey(review.key)" :item="review" :recipient="sender(review) || chatName(review.chatId)"/>
      <p v-if="client.error" class="vs-inline-notice" role="alert">{{client.error}}</p>
    </div>
  </Modal>
  <Modal v-if="task" :open="true" title="确认任务已完成" @update:open="completeId=''">
    <p class="vs-preserve-text">{{task.title}}</p>
    <small class="vs-field-help">{{chatName(task.chatId)}}　{{dueLabel(task,client.now)}}</small>
    <p v-if="client.error" class="vs-inline-notice" role="alert">{{client.error}}</p>
    <div class="vs-form-actions">
      <button class="vs-button" @click="completeId=''">取消</button>
      <button class="vs-button vs-primary" :disabled="!canComplete(task)" @click="complete">标记完成</button>
    </div>
  </Modal>
  <Modal v-if="note" :open="true" :title="memoryTypes[note.category].label" @update:open="noteId=''">
    <p class="vs-preserve-text">{{memoryText(note)}}</p>
    <div class="vs-form-actions"><RouterLink to="/memory" class="vs-button">查看记忆</RouterLink></div>
  </Modal>
</template>
