import {icon} from './art.js';
import {tr} from './i18n.js';
import {folderLabel} from './folder-links.js';
import {createWorkspaceActivity} from './workspace-activity.js';
import {createPasswordField} from './vault-password-field.js';

export function element(tag,className,text){
  const node=document.createElement(tag);
  if(className)node.className=className;
  if(text!==undefined)node.textContent=text;
  return node;
}
export function button(text,className,action){
  const b=element('button',className,text);
  b.type='button';b.onclick=action;
  return b;
}
function glyph(name){
  const span=element('span','space-glyph');
  span.setAttribute('aria-hidden','true');span.innerHTML=icon(name);
  return span;
}
let transferChoiceId=0;
export function noteTransferChoice({label,description,symbol,run}){
  const choice=button('','note-transfer-choice',run);
  const text=element('span','note-transfer-choice-text');
  const detail=element('span','note-transfer-detail',description);
  detail.id='note-transfer-detail-'+(++transferChoiceId);
  text.append(element('strong','',label),detail);
  choice.append(glyph(symbol),text,glyph('chevron'));
  choice.setAttribute('aria-label',label);
  choice.setAttribute('aria-describedby',detail.id);
  return choice;
}
function iconButton(symbol,label,action){
  const b=button('','icon-button',action);
  b.title=label;b.setAttribute('aria-label',label);b.append(glyph(symbol));
  return b;
}
export function checkLabel(label){
  const row=element('label','space-choice'),input=element('input');
  input.type='checkbox';row.append(input,document.createTextNode(label));
  return {row,input};
}

export function unencryptedSyncHint(){
  return tr('Сервер сможет читать заметки без отдельного пароля и их историю.',
    'The server will be able to read notes without a separate password and their history.');
}

export function spaceEncryptionFields(projectProtected,required=false,{sync=false}={}){
  const row=element('div'),choice=checkLabel(tr('Зашифровать пространство','Encrypt space'));
  const fields=element('div','space-passphrase'),error=element('div','vault-error');
  error.setAttribute('role','alert');
  choice.input.checked=required||!!projectProtected;
  choice.row.hidden=required;
  const controls=[];
  function field(label,name){
    const control=createPasswordField(label,{className:'field',name,autocomplete:'new-password',required:false});
    controls.push(control);fields.append(control.element);
    return control.input;
  }
  const password=field(tr('Пароль (от 8 символов)','Password (8+ characters)'),'space-password');
  const confirm=field(tr('Повторите пароль','Confirm password'),'space-confirm');
  fields.append(error);row.append(choice.row,fields);
  const notice=sync?element('p','space-hint',unencryptedSyncHint()):null;
  if(notice)row.append(notice);
  function clearError(){
    error.textContent='';password.removeAttribute('aria-invalid');confirm.removeAttribute('aria-invalid');
  }
  function clear(){
    for(const control of controls){control.input.value='';control.conceal()}
    clearError();
  }
  function setAvailable(available){
    row.hidden=!available;fields.hidden=!available || !choice.input.checked;
    if(notice)notice.hidden=!available || choice.input.checked;
    password.disabled=confirm.disabled=fields.hidden;
    if(fields.hidden)clear();
  }
  function invalid(input,message){
    error.textContent=message;input.setAttribute('aria-invalid','true');input.focus();input.select();
    return false;
  }
  function validate(){
    if(fields.hidden)return true;
    if(Array.from(password.value).length<8)return invalid(password,tr('Введите пароль длиной от 8 символов.','Enter a password with at least 8 characters.'));
    if(!confirm.value || confirm.value!==password.value)return invalid(confirm,tr('Введите тот же пароль ещё раз.','Enter the same password again.'));
    return true;
  }
  fields.oninput=clearError;
  choice.input.onchange=()=>setAvailable(!row.hidden);
  setAvailable(false);
  return {row,setAvailable,clear,validate,get password(){return fields.hidden?'':password.value}};
}

// Keep a pending filesystem operation and its feedback in the same dialog.
export function spaceDialog(dialog,title,onError){
  const {box,close}=dialog(title),shade=box.parentElement;
  box.classList.add('space-dialog');
  const error=element('div','vault-error');error.setAttribute('role','alert');
  const activity=createWorkspaceActivity();
  activity.tabIndex=-1;
  box.append(activity);
  let busy=false;
  function guard(e){
    if(busy && (e.type==='pointerdown' || e.key==='Escape' || e.key==='Tab')){
      e.preventDefault();e.stopPropagation();
    }
  }
  shade.addEventListener('pointerdown',guard,true);shade.addEventListener('keydown',guard,true);
  async function run(action,label=tr('Подождите…','Please wait…')){
    if(busy || !box.isConnected)return;
    const focus=document.activeElement;
    busy=true;box.dataset.working='';error.textContent='';
    box.append(activity);
    // The live status stays accessible while the rest of the dialog is locked.
    const locked=[...box.children].filter(node=>node!==activity && !node.inert);
    for(const node of locked)node.inert=true;
    let active=true, failure;
    function report(message){
      if(active && box.isConnected)activity.setMessage(message);
    }
    report(label);
    activity.focus();
    try{await action(report)}catch(e){failure=onError(e)}
    finally{
      active=false;
      busy=false;
      const restore=document.activeElement===activity || document.activeElement===document.body;
      delete box.dataset.working;
      for(const node of locked)node.inert=false;
      activity.setMessage('');
      if(box.isConnected){
        if(failure)error.textContent=failure;
        if(restore){
          const target=box.contains(focus) && !focus.disabled && focus.getClientRects().length ? focus :
            [...box.querySelectorAll('input:enabled,select:enabled,.button:enabled,button:enabled')].find(el=>el.getClientRects().length);
          target?.focus();
        }
      }
    }
  }
  return {box,close,error,run};
}

export function openCreateSpace({dialog,native,projectProtected,onCreate,onCreated,onError,sourceName,copy=false,requirePassword=false}){
  const moving=sourceName!==undefined;
  const title=copy?tr('Зашифрованная копия пространства','Encrypted copy of space'):
    moving?tr('Перенести пространство в папку','Move space to a folder'):tr('Новое пространство','New space');
  const {box,close,error,run}=spaceDialog(dialog,title,onError);
  const form=element('form'),field=element('label','field',tr('Название','Name')),name=element('input');
  name.name='space-name';
  const suffix=tr(' (копия)',' (copy)');
  name.required=true;name.maxLength=80;name.value=copy?sourceName.slice(0,80-suffix.length)+suffix:sourceName??'';name.autocomplete='off';
  field.append(name);form.append(field);
  if(copy)form.append(element('p','space-hint space-copy-scope',tr('Карта и заметки будут скопированы в другую папку с новым паролем. Исходная папка, её история и прежние копии на сервере сохранят прежнюю защиту.','Your map and notes will be copied to another folder with a new password. The original folder, its history and any existing server copies keep their current protection.')));
  const encryption=spaceEncryptionFields(projectProtected,requirePassword);
  let folder='',suggestedName='';
  const save=element('button','button primary');save.type='submit';
  function update(){
    encryption.setAvailable(!!folder);
    save.textContent=copy?tr('Создать копию','Create copy'):moving?tr('Перенести','Move'):tr('Создать','Create');
    save.disabled=!name.value.trim() || (moving && !folder);
  }
  name.oninput=()=>{suggestedName='';update()};
  if(native?.PickFolder){
    const location=element('div','space-location');
    const caption=element('div','space-label',tr('Место хранения','Storage location'));
    const controls=element('div','space-location-controls'),value=element('span','space-location-value'),options=element('span','space-location-actions');
    const protection=element('p','space-hint');
    const path=element('span'),pathIcon=glyph('layers');
    value.append(pathIcon,path);
    const choose=button('','button secondary space-choose',()=>run(async()=>{
      const selected=await native.PickFolder(tr('Выберите папку','Choose a folder'));
      if(!selected || !box.isConnected)return;
      if(folder!==selected)encryption.clear();
      folder=selected;
      if(!name.value.trim() || name.value===suggestedName)name.value=suggestedName=folderLabel(folder).slice(0,80);
      updateLocation();update();
    },tr('Выбираем папку…','Choosing a folder…')));
    const clear=iconButton('x',tr('Хранить в библиотеке Videron','Store in the Videron library'),()=>{
      folder='';updateLocation();update();choose.focus();
    });
    function updateLocation(){
      path.textContent=folder || (moving?tr('Папка не выбрана','No folder selected'):
        projectProtected?tr('Зашифрованная библиотека Videron','Encrypted Videron library'):tr('Библиотека Videron','Videron library'));
      path.title=path.textContent;
      pathIcon.innerHTML=icon(folder||moving?'folder':projectProtected?'lock':'layers');
      choose.textContent=folder?tr('Сменить папку…','Change folder…'):tr('Выбрать папку…','Choose a folder…');
      clear.hidden=moving||!folder;
      protection.textContent=moving
        ? requirePassword?tr('После выбора папки задайте отдельный пароль пространства.','Choose a folder to set a separate password for this space.'):''
        : projectProtected?tr('Защищено паролем библиотеки. Для отдельного пароля выберите папку.','Protected by the library password. Choose a folder to use a separate password.')
        : tr('Для отдельного пароля выберите папку. Общий пароль библиотеки можно задать в настройках.','Choose a folder to give this space its own password. You can set a shared library password in Settings.');
      protection.hidden=!!folder || copy || !protection.textContent;
    }
    updateLocation();
    options.append(choose,clear);controls.append(value,options);location.append(caption,controls);form.append(location,protection,encryption.row);
  }
  const actions=element('div','dialog-actions');
  actions.append(button(tr('Отмена','Cancel'),'button secondary',close),save);
  form.append(error,actions);box.append(form);update();name.focus();if(moving)name.select();
  form.onsubmit=e=>{
    e.preventDefault();
    const title=name.value.trim();
    if(!title || title.length>80 || (moving&&!folder) || !encryption.validate())return;
    void run(async()=>{
      await onCreate({name:title,folder,password:encryption.password});
      close();onCreated();
    },copy?tr('Создаём зашифрованную копию…','Creating encrypted copy…'):moving?tr('Переносим пространство…','Moving workspace…'):tr('Создаём пространство…','Creating workspace…'));
  };
}

export function openSpaceManager({dialog,entries,active,native,onLink,onDelete,onOpenFolder,onError}){
  const title=tr('Пространства на этом компьютере','Spaces on this computer'),{box,close,error,run}=spaceDialog(dialog,title,onError);
  const list=element('div','space-list'),confirm=element('section','space-confirm');
  box.append(list,confirm,error);confirm.hidden=true;
  for(const entry of entries){
    const {id,name,folder,encrypted}=entry;
    const row=element('div','space-row'),info=element('div','space-info'),heading=element('div','space-heading');
    const label=element('strong','',name);label.title=name;heading.append(label);
    if(active===id){
      const current=glyph('check');current.title=tr('Текущее пространство','Current space');
      heading.append(current,element('span','space-sr',current.title));
    }
    if(encrypted){
      const lock=glyph('lock');lock.title=tr('Зашифровано','Encrypted');heading.append(lock,element('span','space-sr',lock.title));
    }
    const detail=element('span','space-detail',folder||tr('Библиотека Videron','Videron library'));detail.title=detail.textContent;
    info.append(heading,detail);row.append(info);
    if(folder && native){
      row.append(iconButton('folder',tr('Открыть папку','Open folder')+' · '+name,()=>run(()=>onOpenFolder(folder),tr('Открываем папку…','Opening folder…'))));
    }else if(!folder && native && active===id){
      row.append(button(tr('В папку…','Move to folder…'),'button secondary space-link',()=>{close();onLink()}));
    }
    const remove=folder
      ? button(tr('Убрать из списка','Remove from list'),'button secondary space-link',()=>ask(entry,remove))
      : iconButton('trash',tr('Удалить из локальной библиотеки','Delete from local library')+' · '+name,()=>ask(entry,remove));
    if(folder)remove.setAttribute('aria-label',tr('Убрать из списка на этом компьютере','Remove from the list on this computer')+' · '+name);
    row.append(remove);list.append(row);
  }
  function ask({id,name,folder,noteCount},opener){
    list.hidden=true;confirm.hidden=false;confirm.replaceChildren();error.textContent='';
    const heading=box.querySelector('h2'),question=folder?tr('Убрать из списка на этом компьютере?','Remove from the list on this computer?'):
      tr('Удалить из локальной библиотеки?','Delete from the local library?');
    heading.textContent=question;box.setAttribute('aria-label',question);
    const nameLabel=element('strong','space-confirm-name',name);confirm.append(nameLabel);
    const hint=element('p','space-hint');
    const file=checkLabel(tr('Также удалить рабочую копию из этой папки','Also delete the working copy from this folder'));
    const canDeleteFile=!!folder && id===active;
    const actions=element('div','dialog-actions');
    const cancel=button(tr('Отмена','Cancel'),'button secondary',()=>{
      heading.textContent=title;box.setAttribute('aria-label',title);
      list.hidden=false;confirm.hidden=true;error.textContent='';opener.focus();
    });
    const submit=button('','button primary',()=>run(async()=>{
      await onDelete(id,canDeleteFile && file.input.checked);close();
    },file.input.checked && canDeleteFile?tr('Удаляем рабочую копию…','Deleting working copy…'):tr('Убираем пространство…','Removing workspace…')));
    function update(){
      const destroyingFile=canDeleteFile && file.input.checked;
      if(folder){
        hint.textContent=destroyingFile?tr('Из указанной папки будут удалены заметки и история, включая неотправленные правки. Проект на сервере Videron сохранится.',
          'The notes and history in this folder will be deleted, including unsent edits. The project on the Videron server will be preserved.'):
          tr('Заметки останутся в папке. Её можно открыть снова. Если пространство подключено к серверу, другие устройства сохранят к нему доступ.',
            'Your notes will stay in the folder. You can open it again. If this space is synced, other devices will keep access to the server project.');
      }else{
        hint.textContent=tr('Карта и заметки будут удалены из библиотеки.','The map and notes will be deleted from the library.')+
          (Number.isInteger(noteCount)?' '+tr('Заметок','Notes')+' · '+noteCount:'');
      }
      submit.textContent=folder && !destroyingFile?tr('Убрать из списка','Remove from list'):
        destroyingFile?tr('Удалить рабочую копию','Delete working copy'):tr('Удалить из библиотеки','Delete from library');
    }
    file.input.onchange=update;update();confirm.append(hint);
    if(folder){const path=element('p','space-file-path',folder);confirm.append(path)}
    if(canDeleteFile)confirm.append(file.row);
    actions.append(cancel,submit);confirm.append(actions);cancel.focus();
  }
}
