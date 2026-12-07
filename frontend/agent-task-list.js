import { getLanguage, tr } from './i18n.js';
import { agentProgress, agentTaskInfo } from './agent-tasks.js';
import { icon } from './art.js';
import { isProtectedNote } from './note-vault.js';

function element(tag, className, text) {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

const statusOrder = ['blocked','working','pending','done','cancelled'];
const previewRows = 5;

export function agentTaskStatusLabel(status) {
  switch (status) {
    case 'working': return tr('В работе', 'In progress');
    case 'done': return tr('Готово', 'Done');
    case 'blocked': return tr('Нужна помощь', 'Blocked');
    case 'cancelled': return tr('Отменено', 'Cancelled');
    default: return tr('В очереди', 'Pending');
  }
}

export function mountAgentTaskList(noteId, notes, {openNote, setStatus} = {}) {
  const panel = element('section', 've-agent-tasks');
  let previous = [];

  function link(note) {
    const button = element('button', 've-agent-link', note.title || tr('Без названия', 'Untitled'));
    button.type = 'button';
    button.dataset.focusKey = 'open-' + note.id;
    button.onclick = () => openNote?.(note.id);
    return button;
  }
  function row(note) {
    const task = note.agentTask, label = agentTaskStatusLabel(task.status);
    const item = element('div', 've-agent-task');
    item.dataset.status = task.status;
    if (task.status === 'cancelled') {
      const restore = element('button','ve-agent-restore');
      restore.type = 'button';
      restore.disabled = !setStatus;
      restore.dataset.focusKey = 'task-' + note.id;
      restore.title = tr('Вернуть в очередь','Mark as pending');
      restore.setAttribute('aria-label',restore.title + ' · ' + (note.title || tr('Без названия','Untitled')));
      restore.innerHTML = icon('undo');
      restore.onclick = () => setStatus?.(task.rootId,task.key,'pending');
      item.append(restore,link(note),element('span','ve-agent-status',label));
      return item;
    }
    const check = element('input', 've-agent-check');
    check.type = 'checkbox';
    check.checked = task.status === 'done';
    check.disabled = !setStatus;
    check.dataset.focusKey = 'task-' + note.id;
    check.setAttribute('aria-label', (note.title || tr('Без названия', 'Untitled')) + ' · ' + label);
    check.title = check.checked ? tr('Вернуть в очередь', 'Mark as pending') : tr('Отметить выполненной', 'Mark as done');
    check.onchange = () => {
      const next = check.checked ? 'done' : 'pending';
      check.checked = task.status === 'done';
      setStatus?.(task.rootId, task.key, next);
    };
    item.append(check, link(note));
    if (task.status !== 'pending' && task.status !== 'done') {
      item.append(element('span', 've-agent-status', label));
    }
    return item;
  }
  function statusField(task) {
    const field = element('label','ve-agent-state-field', tr('Статус задачи','Task status'));
    const select = element('select','ve-agent-state');
    for (const value of ['pending','working','blocked','done','cancelled']) select.add(new Option(agentTaskStatusLabel(value),value));
    select.value = task.status;
    select.disabled = !setStatus;
    select.dataset.focusKey = 'status';
    select.onchange = () => {
      const next = select.value;
      select.value = task.status;
      setStatus?.(task.rootId,task.key,next);
    };
    field.append(select);
    return field;
  }
  function plan(children,planOpen,closedOpen,extraOpen) {
    const list = element('details','ve-agent-plan');
    list.open = planOpen;
    const summary = element('summary','',tr('Задачи идеи','Idea tasks'));
    summary.dataset.focusKey = 'plan';
    const counted = children.filter(note=>note.agentTask.status!=='cancelled');
    const done = counted.filter(note=>note.agentTask.status==='done').length;
    const count = counted.length
      ? tr('Готово: {done} из {total}', '{done} of {total} done', {done,total:counted.length})
      : tr('Все задачи отменены','All tasks cancelled');
    summary.append(element('span','ve-agent-count',count));
    if (counted.length) {
      const progress = agentProgress(counted.map(note=>note.agentTask));
      const value = done===counted.length ? 100 : Math.min(99,Math.round(progress.ratio*100));
      const effort = tr('По объёму: {percent}','By effort: {percent}',{percent:value+'%'});
      const meter = element('progress','ve-agent-progress');
      meter.max = progress.goal;
      meter.value = progress.value;
      meter.setAttribute('aria-label',tr('Готовность с учётом объёма задач','Progress weighted by effort'));
      meter.setAttribute('aria-valuetext',effort);
      meter.title = effort;
      const byEffort = element('span','ve-agent-effort');
      byEffort.append(meter);
      if (counted.some(note=>note.agentTask.weight!==counted[0].agentTask.weight)) {
        byEffort.append(element('span','ve-agent-percent',effort));
      }
      summary.append(byEffort);
    }
    const open = element('div','ve-agent-rows ve-agent-active'), closed = element('div','ve-agent-rows');
    const extra = element('div','ve-agent-rows ve-agent-active');
    for (const note of children.sort((a,b)=>statusOrder.indexOf(a.agentTask.status)-statusOrder.indexOf(b.agentTask.status))) {
      if (['done','cancelled'].includes(note.agentTask.status)) closed.append(row(note));
      else if (open.childElementCount < previewRows) open.append(row(note));
      else extra.append(row(note));
    }
    list.append(summary,open);
    if (extra.childElementCount) {
      const more = element('details','ve-agent-extra');
      more.open = extraOpen;
      const toggle = element('summary','');
      toggle.dataset.focusKey = 'more';
      const showLabel = () => {
        toggle.textContent = more.open ? tr('Показать меньше','Show fewer') :
          tr('Показать ещё · {count}','Show more · {count}',{count:extra.childElementCount});
      };
      more.ontoggle = showLabel; showLabel();
      more.append(toggle,extra);
      list.append(more);
    }
    if (closed.childElementCount) {
      const history = element('details','ve-agent-closed');
      history.open = closedOpen;
      const toggle = element('summary','',tr('Закрытые ({count})','Closed ({count})',{count:closed.childElementCount}));
      toggle.dataset.focusKey = 'closed';
      history.append(toggle,closed);
      list.append(history);
    }
    return list;
  }
  function refresh(records = notes) {
    const current = records.find(note => note.id === noteId);
    const own = agentTaskInfo(current);
    const parent = own && records.find(note => note.id === own.rootId && !isProtectedNote(note));
    const children = current && !isProtectedNote(current)
      ? records.filter(note => agentTaskInfo(note)?.rootId === noteId) : [];
    // Keep an open status picker and the user's place during unrelated editor and sync refreshes.
    const values = [getLanguage(),parent?.id,parent?.title,parent && own.key,parent && own.status,parent && own.result];
    for (const note of children) values.push(note.id,note.title,note.agentTask.key,note.agentTask.status,note.agentTask.weight);
    if (values.length === previous.length && values.every((value,i)=>value===previous[i])) return;
    previous = values;
    const focused = panel.contains(document.activeElement) && document.activeElement.dataset.focusKey;
    const planOpen = panel.querySelector('.ve-agent-plan')?.open ?? true;
    const closedOpen = panel.querySelector('.ve-agent-closed')?.open ?? false;
    const extraOpen = panel.querySelector('.ve-agent-extra')?.open ?? false;
    const checks = list => Array.from(list.querySelectorAll('.ve-agent-active .ve-agent-check')).filter(node=>!node.closest('details:not([open])'));
    const checkIndex = focused ? checks(panel).indexOf(document.activeElement) : -1;
    const fragment = document.createDocumentFragment();
    panel.setAttribute('aria-label', tr('Задачи идеи','Idea tasks'));
    if (parent) {
      const meta = element('div','ve-agent-parent');
      meta.append(element('span','',tr('Идея','Idea')),link(parent),statusField(own));
      fragment.append(meta);
      if (own.result) {
        const result = element('details','ve-agent-result');
        const summary = element('summary','',tr('Результат','Result'));
        summary.dataset.focusKey = 'result';
        result.open = panel.querySelector('.ve-agent-result')?.open ?? (own.result.length<=320 && own.result.split('\n').length<=4);
        result.append(summary,element('p','',own.result));
        fragment.append(result);
      }
    }
    if (children.length) fragment.append(plan(children,planOpen,closedOpen,extraOpen));
    panel.hidden = !fragment.childNodes.length;
    panel.replaceChildren(fragment);
    if (focused) {
      const same = Array.from(panel.querySelectorAll('[data-focus-key]')).find(node=>node.dataset.focusKey===focused);
      const folded = same?.closest('details:not([open])');
      if (same && (!folded || same===folded.firstElementChild)) same.focus({preventScroll:true});
      else {
        const openChecks = checks(panel);
        const next = checkIndex>=0 && openChecks[Math.min(checkIndex,openChecks.length-1)];
        (next || folded?.firstElementChild || panel.querySelector('summary'))?.focus({preventScroll:true});
      }
    }
  }
  refresh(notes);
  return {element:panel, refresh};
}
