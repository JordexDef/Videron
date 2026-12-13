import { getLanguage, tr } from './i18n.js';
import { validSpaceName } from './data.js';
import { element, button, spaceDialog } from './workspace-ui.js';

const nameKey=name=>name.trim().normalize('NFC').toLowerCase();
const validName=name=>validSpaceName(name.trim()) && !/\p{Cc}/u.test(name);
export function availableBackupName(name,existing){
  return validName(name) && !existing.some(other=>nameKey(other)===nameKey(name));
}

export function suggestedBackupName(spaceName,created,existing){
  const date=new Date(created).toLocaleDateString(getLanguage());
  const prefix=[...spaceName.replace(/\p{Cc}/gu,' ').trim()];
  for(let n=1;;n++){
    const suffix=' · '+date+(n===1?'':' ('+n+')');
    const name=prefix.slice(0,80-[...suffix].length).join('').trimEnd()+suffix;
    if(availableBackupName(name,existing))return name;
  }
}

export function splitBackups({revision,limit,items}){
  if(typeof revision!=='string' || !/^[0-9a-f]{64}$/i.test(revision) ||
     !Number.isInteger(limit) || limit<1 || limit>30 || !Array.isArray(items))throw Error('VD_BACKUP_INVALID');
  const rolling=[],archives=[];
  for(const item of items){
    if(typeof item?.id!=='string' || !item.id || !Number.isSafeInteger(item.created) || !Number.isFinite(new Date(item.created).valueOf()) ||
      !Number.isSafeInteger(item.size) || item.size<0 || typeof item.encrypted!=='boolean' ||
      !['auto','manual','maintenance'].includes(item.kind))throw Error('VD_BACKUP_INVALID');
    (item.kind==='maintenance'?archives:rolling).push(item);
  }
  const newest=(a,b)=>b.created-a.created;
  return {revision,limit,rolling:rolling.sort(newest),archives:archives.sort(newest)};
}

function details(item){
  const units=[tr('Б','B'),tr('КиБ','KiB'),tr('МиБ','MiB'),tr('ГиБ','GiB')];
  const unit=Math.min(3,Math.floor(Math.log(Math.max(1,item.size))/Math.log(1024)));
  const size=(item.size/1024**unit).toLocaleString(getLanguage(),{maximumFractionDigits:1})+' '+units[unit];
  const kind=item.kind==='manual'?tr('Вручную','Manual'):item.kind==='auto'?tr('Автоматически','Automatic'):tr('Архив сервера','Server archive');
  return kind+' · '+size+' · '+(item.encrypted?tr('Зашифровано','Encrypted'):tr('Без шифрования','Unencrypted'));
}

function dateLabel(item){
  return new Date(item.created).toLocaleString(getLanguage(),{dateStyle:'medium',timeStyle:'medium'});
}

export function showServerBackups({dialog,spaceName,existing,load,create,setLimit,restore,onError}){
  function message(e){
    const code=String(e?.message||e).split('|')[0];
    if((code==='VD_BACKUP_MISSING'||code==='VD_CHANGED') && tools.hidden){
      content.replaceChildren();tools.hidden=false;
    }
    if(code==='VD_BACKUPS_UNSUPPORTED')return tr('Обновите сервер Videron, чтобы управлять копиями.','Update your Videron server to manage backups.');
    if(code==='VD_BACKUP_MISSING')return tr('Этой копии больше нет. Обновите список.','This backup is no longer available. Refresh the list.');
    if(code==='VD_BACKUP_INVALID')return tr('Не удалось проверить резервную копию. Выберите другую.','Could not verify this backup. Choose another one.');
    if(code==='VD_CHANGED')return tr('Данные изменились. Обновите список и повторите попытку.','Something changed. Refresh the list and try again.');
    return onError(e);
  }
  const {box,close,error,run}=spaceDialog(dialog,tr('Резервные копии на сервере','Server backups'),message);
  box.classList.add('space-server-dialog','server-backups');
  const content=element('div'),tools=element('div','dialog-actions');
  const refresh=button(tr('Обновить','Refresh'),'button secondary',()=>update(load,tr('Загружаем копии…','Loading backups…')));
  const done=button(tr('Готово','Done'),'button secondary',close);
  const notice=element('p','space-hint backup-notice');
  notice.setAttribute('role','status');
  tools.append(refresh,done);
  box.append(element('p','backup-space',spaceName),content,notice,error,tools);
  function update(request,label,success=''){
    return run(async()=>{
      notice.textContent='';
      const catalog=await request();
      if(!box.isConnected)return;
      render(splitBackups(catalog));
      notice.textContent=success;
    },label);
  }
  function panel(title,description,accept,back){
    const controls=element('div','dialog-actions');
    controls.append(button(tr('Назад','Back'),'button secondary',back),accept);
    notice.textContent='';error.textContent='';
    content.replaceChildren(element('h3','backup-heading',title),element('p','space-hint',description),controls);
    tools.hidden=true;
    controls.firstChild.focus();
    return controls;
  }
  function openCopy(item,back){
    const form=element('form');
    const submit=button(tr('Создать и открыть','Create and open'),'button primary');
    submit.type='submit';
    const controls=panel(tr('Восстановить в новое пространство','Restore as a new space'),
      dateLabel(item)+' · '+details(item),submit,back);
    const field=element('label','field',tr('Название нового пространства','New space name'));
    const input=element('input');
    input.autocomplete='off';input.required=true;
    input.value=suggestedBackupName(spaceName,item.created,existing);
    field.append(input);
    const security=item.encrypted?tr('Пароль пространства сохранится.','The same space password will work.'):tr('Копия будет без шифрования.','The copy will be unencrypted.');
    const hint=element('p','space-hint',tr('Откроется отдельная копия на этом компьютере без синхронизации. Исходное пространство останется без изменений.',
      'A separate local copy will open with sync off. The original space will stay unchanged.')+' '+security);
    controls.before(form);form.append(field,hint,controls);
    function validate(){
      submit.disabled=!availableBackupName(input.value,existing);
      error.textContent=!submit.disabled?'':validName(input.value)
        ?tr('Это название уже занято.','This name is already in use.')
        :tr('Введите название от 1 до 80 символов.','Enter a name between 1 and 80 characters.');
      input.setAttribute('aria-invalid',String(submit.disabled));
    }
    input.oninput=validate;
    form.onsubmit=e=>{
      e.preventDefault();validate();
      if(!submit.disabled)run(async()=>{
        await restore(item,input.value.trim());
        if(box.isConnected)close();
      },tr('Восстанавливаем в новое пространство…','Restoring to a new space…'));
    };
    input.focus();input.select();
  }
  function render(catalog){
    const {rolling,archives,limit,revision}=catalog;
    error.textContent='';notice.textContent='';tools.hidden=false;
    const select=element('select'),line=element('div','backup-toolbar');
    const label=element('label','backup-count',tr('Хранить копий','Backups to keep'));
    for(let i=1;i<=30;i++)select.append(new Option(String(i),String(i)));
    select.value=String(limit);label.append(select);
    const back=()=>{render(catalog);content.querySelector('select').focus()};
    function apply(change){
      const next=change?Number(select.value):limit;
      const amount=rolling.length+(change?0:1)-next;
      const save=()=>change
        ?update(()=>setLimit(next,revision),tr('Меняем лимит…','Updating limit…'),tr('Лимит сохранён.','Limit saved.'))
        :update(()=>create(revision),tr('Создаём копию…','Creating backup…'),tr('Копия создана.','Backup created.'));
      if(amount<=0)return save();
      panel(change?tr('Сократить число копий до {count}?','Reduce the backup limit to {count}?',{count:next}):tr('Создать новую копию?','Create a new backup?'),
        tr('С сервера будут удалены самые старые копии ({count}), в том числе созданные вручную. Отменить удаление нельзя.',
          'The server will delete the oldest backups ({count}), including any manual copies among them. This cannot be undone.',{count:amount}),
        button(change?tr('Сократить лимит','Reduce limit'):tr('Создать копию','Create backup'),'button server-delete-confirm',save),back);
    }
    const save=button(tr('Сохранить','Save'),'button primary',()=>apply(true));
    const snapshot=button(tr('Создать копию','Create backup'),'button primary',()=>apply(false));
    snapshot.disabled=!create;
    select.onchange=()=>{save.hidden=Number(select.value)===limit;snapshot.hidden=!save.hidden};
    select.onchange();
    line.append(label,save,snapshot);
    const list=element('div','backup-list');
    function row(item){
      const row=element('div','backup-row'),info=element('div');
      row.dataset.kind=item.kind;
      const date=dateLabel(item)+(item===rolling[0] && rolling.length>1?' · '+tr('Последняя','Latest'):'');
      info.append(element('strong','',date),element('span','',details(item)));
      const action=button(tr('Восстановить…','Restore…'),'button secondary',()=>openCopy(item,back));
      action.setAttribute('aria-label',tr('Восстановить копию от {date}…','Restore backup from {date}…',{date}));
      row.append(info,action);list.append(row);
    }
    for(const item of rolling)row(item);
    if(!rolling.length)list.append(element('p','space-hint',tr('Пока нет автоматических или ручных копий.','No automatic or manual backups yet.')));
    if(archives.length){
      list.append(element('h3','backup-heading',tr('Архивы обслуживания','Maintenance archives')),
        element('p','space-hint',tr('Эти копии хранятся отдельно и не входят в лимит.','These backups are stored separately and do not count toward the limit.')));
      for(const item of archives)row(item);
    }
    content.replaceChildren(line,element('p','space-hint',tr('Сервер создаёт копию раз в сутки, если были изменения. При заполнении лимита новые копии заменяют старые, в том числе ручные.',
      'The server backs up changes daily. At the limit, new backups replace the oldest ones, including manual backups.')),list);
    if(!create)line.after(element('p','space-hint',tr('Возобновите синхронизацию, чтобы создать копию.','Resume sync to create a backup.')));
  }
  refresh.click();
}
