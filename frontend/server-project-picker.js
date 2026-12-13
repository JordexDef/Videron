import { validSpaceName } from './data.js'
import { folderLabel } from './folder-links.js'
import { tr } from './i18n.js'
import { spaceEncryptionFields, unencryptedSyncHint } from './workspace-ui.js'
import { icon } from './art.js'

const newProject = 'new-project', chooseProject = 'choose-project', browse = 'browse', custom = 'custom'
const projectTitle = project => project.name || tr('Основной проект','Main project')
const validName = name => validSpaceName(name.trim()) && !/[\u0000-\u001f\u007f-\u009f]/u.test(name)
const sameFolder = (a,b) => a === b || (/^(?:[a-z]:|\\\\)/i.test(a) && a.toLowerCase() === b.toLowerCase())

export function mountServerProjectPicker(host,params) {
  const {native,catalog,spaceName,connection,projectProtected,run,close,clearError,
    onPrepareFolder,onJoin,onConnect,onFindCopies,onNewProject,onMoveFolder,onSync,onTicketError,
    onRenameServerProject,onDeleteServerProject} = params
  let selected=params.verified, customFolder='', copies=[], touched=false, search=0
  let folder=params.folder, location='', created=null, managing=!!connection, publishForm=false
  const projects=[...catalog.projects]
  const currentId=()=>selected.projectId || ''
  host.replaceChildren()
  function field(label,tag,parent=host) {
    const row=document.createElement('label'),input=document.createElement(tag)
    input.setAttribute('aria-label',label)
    row.className='field';row.append(document.createTextNode(label),input);parent.append(row)
    return {row,input}
  }
  const projectLine=document.createElement('div')
  projectLine.className='server-project-line';host.append(projectLine)
  const project=field(tr('Проект на сервере','Server project'),'select',projectLine)
  const mounted=()=>host.isConnected && host.contains(project.input)
  const links=document.createElement('div'), panel=document.createElement('div'), settings=document.createElement('div')
  links.className='server-project-links';panel.className='server-project-change';panel.hidden=true
  panel.setAttribute('role','group')
  const manage=action('','icon-button server-project-manage',()=>{managing=!managing;update()},'more')
  const manageLabel=tr('Действия с проектом на сервере','Server project actions')
  manage.setAttribute('aria-label',manageLabel);manage.title=manageLabel
  links.id='server-project-actions';manage.setAttribute('aria-controls',links.id)
  projectLine.append(manage);host.append(links,panel,settings)
  const name=field(tr('Название нового проекта','New project name'),'input',settings)
  name.input.maxLength=80;name.input.autocomplete='off'
  const source=field(tr('Содержимое нового проекта','New project contents'),'select',settings)
  source.input.add(new Option(tr('Заметки из «{name}»','Notes from “{name}”',{name:spaceName}),'space'))
  source.input.add(new Option(tr('Пустой проект','Empty project'),'empty'))
  const details=document.createElement('details'),summary=document.createElement('summary')
  details.className='server-project-options'
  details.open=!!connection
  details.append(summary);settings.append(details)
  const path=field(tr('Рабочая папка на этом компьютере','Working folder on this computer'),'select',details)
  const content=field(tr('Что сохранить в выбранной папке','Contents of the selected folder'),'select',details)
  const encryption=spaceEncryptionFields(projectProtected,false,{sync:true})
  const hint=document.createElement('p')
  hint.className='space-hint server-project-hint';hint.setAttribute('aria-live','polite')
  const actions=document.createElement('div'),apply=document.createElement('button')
  apply.type='button';apply.className='button primary'
  actions.className='dialog-actions';actions.append(apply)
  settings.append(encryption.row,hint,actions)
  // An occupied server project can only be opened. Publish local notes to a separate project.
  const canPublish=!connection && !!(folder || onPrepareFolder)
  const publish=action(tr('Подключить это пространство…','Connect this space…'),'button secondary',()=>beginNew(true))
  const back=action(tr('Назад','Back'),'button secondary',()=>{populateAvailable();project.input.focus()})
  actions.prepend(back,publish)

  function action(label,style,click,symbol) {
    const button=document.createElement('button')
    button.type='button';button.className=style;button.onclick=click
    if(symbol)button.innerHTML=icon(symbol)
    button.append(document.createTextNode(label))
    return button
  }
  const rename=action(tr('Переименовать','Rename'),'server-project-link',()=>editProject('rename'), 'edit')
  const remove=action(tr('Удалить с сервера…','Delete from server…'),'server-project-link',()=>editProject('delete'), 'trash')
  links.append(rename,remove)
  if(connection && !catalog.canManage && onRenameServerProject && onDeleteServerProject){
    const info=document.createElement('p')
    info.className='space-hint'
    info.textContent=tr('Для переименования и удаления проектов обновите Videron Sync на сервере.',
      'Update Videron Sync on the server to rename or delete projects.')
    host.insertBefore(info,panel)
  }
  function showSettings(focus) {
    panel.hidden=true;panel.replaceChildren();project.input.disabled=false;update()
    if(focus)focus.focus()
  }
  function editProject(mode) {
    const target=projects.find(p=>p.id===project.input.value)
    if(!target || !catalog.canManage || !panel.hidden)return
    const title=projectTitle(target),isRename=mode==='rename'
    const trigger=isRename?rename:remove
    panel.hidden=false;settings.hidden=true;links.hidden=true;project.input.disabled=true;manage.disabled=true;apply.disabled=true
    manage.setAttribute('aria-expanded','false')
    encryption.setAvailable(false)
    const summary=document.createElement('strong'),detail=document.createElement('p')
    summary.className='space-confirm-name'
    summary.textContent=isRename?tr('Переименовать «{name}»','Rename “{name}”',{name:title}):
      tr('Удалить «{name}» с сервера?','Delete “{name}” from the server?',{name:title})
    panel.setAttribute('aria-label',summary.textContent)
    detail.className='space-hint';detail.id='server-project-change-details'
    panel.setAttribute('aria-describedby',detail.id)
    detail.textContent=isRename?tr('Новое имя появится в списке проектов на всех устройствах.','The new name will appear in the project list on every device.'):
      tr('Сервер удалит заметки, историю проекта и его автоматические и ручные резервные копии. Синхронизация прекратится на всех устройствах. Архивы обслуживания и рабочие копии на компьютерах сохранятся.',
         'The server will delete the notes, project history, and automatic and manual backups. Sync will stop on every device. Maintenance archives and local working copies will remain available.')
    panel.append(summary,detail)
    const input=isRename?field(tr('Новое название на сервере','New server project name'),'input',panel).input:null
    const buttons=document.createElement('div');buttons.className='server-change-buttons'
    const cancel=action(tr('Отмена','Cancel'),'button secondary',()=>showSettings(trigger))
    const confirm=action(isRename?tr('Сохранить название','Save name'):tr('Удалить для всех','Delete for everyone'),
      isRename?'button primary':'button server-delete-confirm',()=>run(async()=>{
        try{
          if(isRename){
            const result=await onRenameServerProject(selected.ticket,target.id,input.value.trim(),target.name)
            if(!mounted())return
            selected=result;target.name=result.projectName
            populateProjects(currentId());showSettings()
            requestAnimationFrame(()=>{if(mounted())rename.focus()})
          }else{
            await onDeleteServerProject(selected.ticket,target.id,target.name)
            if(mounted())close()
          }
        }catch(error){
          // A renamed or deleted project requires a fresh choice before the next destructive action.
          if(['VD_PROJECT_CHANGED','VD_PROJECT_DELETED','VD_PROJECT_MISSING'].includes(String(error?.message||error).split('|')[0])){
            showSettings()
            await reloadProjects()
          }
          ticketFailure(error)
        }
      },isRename?tr('Сохраняем название…','Saving the name…'):tr('Удаляем проект с сервера…','Deleting the server project…')))
    confirm.setAttribute('aria-describedby',detail.id)
    buttons.append(cancel,confirm);panel.append(buttons)
    if(input){
      input.value=title;input.autocomplete='off'
      input.oninput=()=>{confirm.disabled=!validName(input.value)||input.value.trim()===title}
      input.oninput();input.focus();input.select()
    }else cancel.focus()
    panel.onkeydown=e=>{
      if(e.key==='Escape'){e.preventDefault();e.stopPropagation();cancel.click()}
      else if(e.key==='Enter' && !e.isComposing){
        e.stopPropagation()
        if(input && e.target===input){e.preventDefault();confirm.click()}
      }
    }
  }

  function isCurrent(){return !!connection && currentId()===(connection.projectId||'')}
  function isNew(){return project.input.value===newProject || (!content.row.hidden && content.input.value==='empty') || !!created}
  function publishingCurrent(){return canPublish && (project.input.value===newProject || !!created) && source.input.value==='space'}
  function isCustom(){return location===custom && !!customFolder}
  function chosenFolder(){return isCustom()?customFolder:copies.find(copy=>copy.folder===location)?.folder||''}
  function populateProjects(value) {
    project.input.replaceChildren(...projects.map(item=>new Option(projectTitle(item),item.id)))
    if(value===chooseProject){
      const prompt=new Option(tr('Выберите проект…','Choose a project…'),chooseProject)
      prompt.disabled=true;project.input.add(prompt,0)
    }
    if(catalog.supported)project.input.add(new Option(tr('＋ Новый проект…','＋ New project…'),newProject))
    project.input.value=value
    project.row.hidden=!catalog.supported
  }
  function populateLocations() {
    const useCurrent=publishingCurrent() || (!isNew() && (isCurrent() || (!connection && !selected.hasSpace && folder)))
    const defaultLabel=useCurrent && folder ? tr('Текущая папка','Current folder')+' · '+folderLabel(folder)
      : tr('По умолчанию','Default folder')
    path.input.replaceChildren(new Option(defaultLabel,''))
    for(const copy of copies){
      if((useCurrent && folder && sameFolder(copy.folder,folder)) || (isCustom() && sameFolder(copy.folder,customFolder)))continue
      const item=new Option((copy.name||folderLabel(copy.folder))+' · '+copy.folder,copy.folder)
      item.title=copy.folder;path.input.add(item)
    }
    if(customFolder)path.input.add(new Option(customFolder,custom))
    if(native.PickFolder)path.input.add(new Option(tr('Выбрать папку…','Choose folder…'),browse))
    path.input.value=location
    if(path.input.selectedIndex<0){location='';path.input.value=''}
    path.input.title=chosenFolder() || (useCurrent && folder) || defaultLabel
    summary.textContent=tr('Папка на компьютере · {folder}','Local folder · {folder}',{
      folder:chosenFolder()?folderLabel(chosenFolder()):useCurrent && folder?folderLabel(folder):tr('автоматически','automatic')
    })
    summary.title=path.input.title
  }
  function update() {
    const value=project.input.value
    manage.hidden=!catalog.canManage || !onRenameServerProject || !onDeleteServerProject || value===newProject || value===chooseProject || !!created
    manage.disabled=!panel.hidden
    links.hidden=manage.hidden || !managing || manage.disabled
    manage.setAttribute('aria-expanded',String(!links.hidden))
    projectLine.hidden=project.row.hidden || publishForm
    settings.hidden=!panel.hidden
    const same=isCurrent(),has=selected.hasSpace
    const keepText=same || (!has && (folder || onPrepareFolder) && !connection)
      ? tr('Перенести содержимое текущего пространства','Move the current workspace here')
      : tr('Открыть рабочую копию проекта с сервера','Open a copy of the server project')
    content.input.options[0].textContent=keepText
    content.row.hidden=!isCustom() || !catalog.supported || project.input.value===newProject || !!created
    const fresh=isNew(),publishing=publishingCurrent(),needsChoice=value===chooseProject
    publish.hidden=!canPublish || !catalog.supported || fresh || !needsChoice && !has
    back.hidden=!publishForm || !projects.length
    apply.hidden=needsChoice
    details.hidden=needsChoice
    name.row.hidden=!fresh
    name.input.readOnly=!!created
    source.row.hidden=publishForm || !canPublish || value!==newProject && !created
    source.input.disabled=!!created
    encryption.setAvailable(!settings.hidden && !needsChoice && (fresh ? !publishing || !folder : !has && !same && (!!connection || !folder)))
    let label
    if(publishing)label=tr('Создать и подключить','Create and connect')
    else if(fresh)label=tr('Создать проект','Create project')
    else if(same)label=isCustom()?tr('Перенести в эту папку','Move to this folder'):chosenFolder()?tr('Открыть копию','Open working copy'):tr('Синхронизировать','Sync now')
    else if(has)label=tr('Открыть проект','Open project')
    else label=connection || (!folder && !onPrepareFolder)?tr('Создать рабочую копию','Create working copy'):tr('Подключить это пространство','Connect this space')
    apply.textContent=label
    apply.disabled=settings.hidden || needsChoice || fresh && !validName(name.input.value)
    if(needsChoice)hint.textContent=''
    else if(publishing)hint.textContent=tr('Карта и заметки из «{name}» будут синхронизироваться с отдельным проектом на сервере.',
      'The map and notes from “{name}” will sync to a separate project on the server.',{name:spaceName})
    else if(fresh)hint.textContent=tr('На сервере появится новый пустой проект.','A new empty project will be created on the server.')
    else if(same && isCustom())hint.textContent=tr('Заметки и подключение переедут вместе с рабочей копией.','The working copy will move with its notes and server connection.')
    else if(!has && !connection && (folder || onPrepareFolder))hint.textContent=tr('Заметки из «{name}» будут отправлены в этот проект.','Notes from “{name}” will be uploaded to this project.',{name:spaceName})
    else if(has && !same)hint.textContent=tr('«{name}» откроется на этом компьютере как отдельное пространство.',
      '“{name}” will open as a separate space on this computer.',{name:projectTitle(selectedProject())})
    else hint.textContent=''
    const uploadsCurrent=publishing || (!fresh && !needsChoice && !has && !same && !connection)
    if(uploadsCurrent && folder && params.folderEncrypted===false)hint.textContent+=' '+unencryptedSyncHint()
    hint.hidden=!hint.textContent
  }
  function resetLocation() {
    clearError();encryption.clear()
    customFolder='';location='';copies=[];touched=false;created=null;content.input.value='keep';name.input.value=''
    source.input.value='empty'
    managing=!!connection;publishForm=false
    details.open=!!connection
    populateLocations();update()
  }
  function selectedProject(){return projects.find(item=>item.id===currentId()) || {name:selected.projectName}}
  function beginNew(current){
    ++search;project.input.value=newProject;resetLocation()
    if(current){publishForm=true;source.input.value='space';name.input.value=spaceName}
    populateLocations();update();name.input.focus();name.input.select()
  }
  async function findCopies() {
    const attempt=++search
    if(!onFindCopies || !selected.hasSpace || project.input.value===newProject)return
    let found
    try {found=await onFindCopies(selected.ticket)} catch {return}
    if(attempt!==search || !mounted())return
    copies=found
    if(!touched && !isCurrent() && copies.length)location=copies[0].folder
    populateLocations();update()
  }
  function ticketFailure(error){
    const reason=String(error?.message||error).split('|')[0]
    if(mounted() && ['VD_SERVER_TICKET','VD_SERVER_AUTH','VD_SERVER_CERT','VD_SERVER_CODE'].includes(reason))onTicketError()
    throw error
  }
  function populateAvailable() {
    const available=!selected.projectDeleted && projects.some(p=>p.id===currentId())
    populateProjects(available?currentId():projects.length?chooseProject:newProject)
    resetLocation()
    if(available)void findCopies()
    else if(project.input.value===newProject && canPublish)beginNew(true)
  }
  async function reloadProjects() {
    const fresh=await native.ListServerProjects(selected.ticket)
    if(!mounted())return
    projects.splice(0,projects.length,...fresh.projects)
    catalog.supported=fresh.supported;catalog.canManage=fresh.canManage
    const entry=projects.find(p=>p.id===currentId())
    if(entry)selected=await native.SelectServerProject(selected.ticket,entry.id)
    if(!mounted())return
    populateAvailable()
  }
  project.input.onchange=()=>{
    const id=project.input.value
    encryption.clear()
    if(id===newProject){beginNew(false);return}
    run(async()=>{
      try {selected=await native.SelectServerProject(selected.ticket,id)}
      catch(error){
        project.input.value=created?newProject:currentId()
        if(['VD_PROJECT_DELETED','VD_PROJECT_MISSING'].includes(String(error?.message||error).split('|')[0]))await reloadProjects()
        ticketFailure(error)
      }
      if(!mounted())return
      const entry=projects.find(p=>p.id===id)
      if(entry){entry.name=selected.projectName||'';populateProjects(id)}
      resetLocation();void findCopies()
    },tr('Получаем сведения о проекте…','Loading project details…'))
  }
  path.input.onchange=()=>{
    if(path.input.value!==browse){
      if(location!==path.input.value)encryption.clear()
      location=path.input.value;touched=true;populateLocations();update();return
    }
    path.input.value=location
    run(async()=>{
      const dir=await native.PickFolder(tr('Выберите папку','Choose a folder'))
      if(!dir || !mounted())return
      if(!sameFolder(chosenFolder(),dir))encryption.clear()
      touched=true
      if(folder && sameFolder(folder,dir) && isCurrent()){location='';customFolder=''}
      else if(copies.some(copy=>sameFolder(copy.folder,dir)))location=copies.find(copy=>sameFolder(copy.folder,dir)).folder
      else {location=custom;customFolder=dir}
      populateLocations();update()
    },tr('Выберите папку в открывшемся окне…','Choose a folder in the system dialog…'))
  }
  content.input.add(new Option('','keep'))
  content.input.add(new Option(tr('Начать новый пустой проект','Start a new empty project'),'empty'))
  content.input.onchange=()=>{encryption.clear();update();if(!name.row.hidden)name.input.focus()}
  source.input.onchange=()=>{clearError();encryption.clear();populateLocations();update()}
  name.input.oninput=()=>{clearError();update()}
  function closeProjectActions(e){
    if(e.key==='Escape' && !links.hidden){
      e.preventDefault();e.stopPropagation();managing=false;update();manage.focus()
    }
  }
  links.onkeydown=manage.onkeydown=closeProjectActions
  async function uploadSpace(dest,report){
    if(!folder){
      report(tr('Готовим рабочую копию…','Preparing the working copy…'))
      folder=await onPrepareFolder(dest,encryption.password,selected.ticket)
      if(!folder || !mounted())return false
      update()
    }else if(isCustom() && !sameFolder(folder,dest)){
      report(tr('Переносим рабочую копию…','Moving the working copy…'))
      if(await onMoveFolder(dest)===false || !mounted())return false
      folder=dest
    }
    report(tr('Подключаем пространство…','Connecting the space…'))
    return onConnect(selected.ticket)
  }
  async function applySelection(report){
    const fresh=isNew(),publishing=publishingCurrent(),dest=chosenFolder()
    try {
      let result
      if(fresh){
        const title=name.input.value.trim()
        report(tr('Создаём проект…','Creating the project…'))
        if(!created){
          if(dest && !(publishing && folder && sameFolder(folder,dest)) && native.InspectSpaceFolder && (await native.InspectSpaceFolder(dest)).exists)
            throw new Error('VD_SPACE_EXISTS')
          if(!mounted())return
          selected=await native.CreateServerProject(selected.ticket,title)
          if(!mounted())return
          created=selected
          projects.push({id:currentId(),name:title})
          populateProjects(currentId());update()
        }
        if(publishing)result=await uploadSpace(dest,report)
        else{
          report(tr('Готовим рабочую копию…','Preparing the working copy…'))
          result=await onNewProject(selected.ticket,title,dest,encryption.password)
        }
      }else if(isCurrent() && isCustom()){
        report(tr('Переносим рабочую копию…','Moving the working copy…'))
        result=await onMoveFolder(dest)
      }else if(isCurrent() && !dest){
        report(tr('Синхронизируем проект…','Syncing the project…'))
        result=await onSync()
      }else if(selected.hasSpace){
        report(tr('Открываем проект…','Opening the project…'))
        result=await onJoin(selected.ticket,dest,!!dest && !isCustom(),report)
      }else if(connection || (!folder && !onPrepareFolder)){
        report(tr('Создаём рабочую копию…','Creating the working copy…'))
        result=await onNewProject(selected.ticket,selected.projectName||tr('Основной проект','Main project'),dest,encryption.password)
      }else result=await uploadSpace(dest,report)
      if(!mounted())return
      if(result?.savedFolder){
        copies=[{folder:result.savedFolder},...copies.filter(copy=>!sameFolder(copy.folder,result.savedFolder))]
        location=result.savedFolder;customFolder='';touched=true
        populateLocations();update()
        hint.hidden=false;hint.textContent=tr('Копия сохранена. Чтобы открыть её, введите пароль пространства.','Your copy has been saved. Enter the space password to open it.')
      }else if(result!==false)close()
    }catch(error){ticketFailure(error)}
  }
  apply.onclick=()=>{if(encryption.validate())return run(applySelection)}
  populateAvailable()
  return {apply,actions,clear:encryption.clear,focus:()=> (publishForm?name.input:projectLine.hidden?apply:project.input).focus()}
}
