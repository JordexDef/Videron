import { icon } from './art.js'
import { tr } from './i18n.js'
import { folderLabel } from './folder-links.js'
import { checkLabel, spaceDialog, spaceEncryptionFields, unencryptedSyncHint } from './workspace-ui.js'
import { lastServerAddress, rememberServerAddress } from './server-address.js'
import { mountServerProjectPicker } from './server-project-picker.js'
import { createPasswordField, concealPasswordField } from './vault-password-field.js'
import { showServerBackups } from './workspace-backups.js'

let dismissCurrent = null
export function dismissWorkspaceServer() { dismissCurrent?.() }

export function openServerBackups({dialog,...options}){
  dismissWorkspaceServer()
  showServerBackups({...options,dialog:title=>{
    const view=dialog(title,true,()=>{if(dismissCurrent===view.close)dismissCurrent=null})
    dismissCurrent=view.close
    return view
  }})
}

function node(tag, kind, text) {
  const el=document.createElement(tag)
  if(kind)el.className=kind
  if(text!==undefined)el.textContent=text
  return el
}
function action(label, primary, handler) {
  const b=node('button','button '+(primary?'primary':'secondary'),label)
  b.type='button';b.onclick=handler
  return b
}
function field(label, type) {
  const row=node('label','field',label), input=node('input')
  input.type=type;input.autocomplete='off';input.spellcheck=false
  row.append(input)
  return {row,input}
}

export function openWorkspaceServer(options){
  const {dialog,native,folder:initialFolder,spaceName,projectProtected,connection,onPrepareFolder,onFindCopies,onConnect,onJoin,onDisconnect,onSync,onError}=options
  let folder=initialFolder
  dismissWorkspaceServer()
  const {box,error,run,close}=spaceDialog(dialog,connection?tr('Настройки синхронизации','Sync settings'):tr('Подключиться к серверу','Connect to server'),onError)
  box.classList.add('space-server-dialog')

  let clearCredentials=()=>{}
  function dismiss(){clearCredentials();close()}
  dismissCurrent=dismiss
  // The dialog shell also supports closing via X, the backdrop and Escape.
  const observer=new MutationObserver(()=>{
    if(box.isConnected)return
    observer.disconnect();clearCredentials()
    if(dismissCurrent===dismiss)dismissCurrent=null
  })
  observer.observe(box.parentElement.parentElement,{childList:true})

  function perform(callback,label){return run(async report=>{
    const result=await callback(report)
    if(result!==false && box.isConnected)dismiss()
  },label)}
  if(connection){
    rememberServerAddress(connection.address)
    const address=node('p','server-address',connection.address)
    const projectName=node('p','space-hint',connection.projectName||tr('Основной проект','Main project'))
    const setting=checkLabel(tr('Подключаться при открытии пространства','Connect when this space opens'))
    setting.input.checked=options.autoConnect!==false
    const hint=node('p','space-hint',tr('«Отключить на этом компьютере» удалит сохранённое подключение. Локальная копия и проект на сервере сохранятся.',
      'Disconnect on this computer removes the saved connection. Your local copy and the server project remain available.'))
    const actions=node('div','dialog-actions')
    const projects=node('div','server-projects')
    const sync=options.onProtect?action(tr('Ввести пароль пространства…','Enter space password…'),true,()=>{dismiss();options.onProtect()}):
      action(options.paused ? tr('Подключиться','Connect') : tr('Синхронизировать','Sync now'),true,()=>
      perform(onSync,tr('Синхронизируем проект…','Syncing the project…')))
    setting.input.onchange=()=>run(async()=>{
      const enabled=setting.input.checked
      try{await options.onAutoConnectChange(enabled)}
      catch(error){setting.input.checked=!enabled;throw error}
      if(enabled && options.paused && box.isConnected)dismiss()
    },tr('Сохраняем настройку…','Saving preference…'))
    const manage=action(tr('Проекты и папка…','Projects and folder…'),false,()=>run(async()=>{
      const profile=await native.ConnectedServerTicket(folder)
      if(!box.isConnected){discard(profile.ticket);return}
      clearCredentials=()=>discard(profile.ticket)
      const catalog=await native.ListServerProjects(profile.ticket).catch(error=>{clearCredentials();throw error})
      if(!box.isConnected)return
      const reset=()=>{
        clearCredentials();clearCredentials=()=>{}
        actions.hidden=false;hint.hidden=false;projectName.hidden=false;setting.row.hidden=false;projects.replaceChildren()
        requestAnimationFrame(()=>{if(box.isConnected && !actions.hidden)manage.focus()})
      }
      projectName.textContent=profile.projectName||tr('Основной проект','Main project')
      const rename=options.onRenameServerProject && (async(...args)=>{
        const result=await options.onRenameServerProject(...args)
        if((result.projectId||'')===(connection.projectId||''))projectName.textContent=result.projectName
        return result
      })
      const picker=mountServerProjectPicker(projects,{...options,verified:profile,catalog,run,clearError:()=>{error.textContent=''},close:dismiss,onTicketError:reset,
        onRenameServerProject:rename})
      clearCredentials=()=>{picker.clear();discard(profile.ticket)}
      const back=action(tr('Назад','Back'),false,reset)
      picker.actions.prepend(back)
      actions.hidden=true;hint.hidden=true;projectName.hidden=true;setting.row.hidden=true
      requestAnimationFrame(()=>{if(box.isConnected && actions.hidden)picker.focus()})
    },tr('Получаем список проектов…','Loading the project list…')))
    if(native.ConnectedServerTicket && native.ListServerProjects && options.onNewProject)actions.append(manage)
    if(options.onBackups)actions.append(action(tr('Резервные копии…','Server backups…'),false,()=>{dismiss();options.onBackups()}))
    if(options.onDevices)actions.append(action(tr('Устройства сервера…','Server devices…'),false,()=>{dismiss();options.onDevices()}))
    actions.append(action(tr('Отключить на этом компьютере','Disconnect on this computer'),false,()=>perform(onDisconnect,tr('Отключаем рабочую копию…','Disconnecting the working copy…'))),sync)
    box.append(address,projectName)
    if(options.onAutoConnectChange)box.append(setting.row)
    box.append(hint,projects,error,actions);actions.lastElementChild.focus()
    return
  }

  const form=node('form'), credentials=node('div'), legacy=node('div')
  form.autocomplete='off'
  const address=field(tr('Адрес сервера','Server address'),'text')
  address.input.placeholder='sync.example.net';address.input.inputMode='url';address.input.autocapitalize='none'
  address.input.value=lastServerAddress()
  const password=field(tr('Пароль сервера','Server password'),'password')
  error.id='server-signin-error'
  function clearFieldError(){
    for(const input of [address.input,password.input]){
      input.removeAttribute('aria-invalid')
      input.removeAttribute('aria-describedby')
    }
  }
  function fieldError(input,message,focus=true){
    clearFieldError()
    input.setAttribute('aria-invalid','true')
    input.setAttribute('aria-describedby',error.id)
    error.textContent=message
    if(focus){input.focus();input.select()}
  }
  credentials.append(address.row,password.row)
  const code=field(tr('Код подключения','Pairing code'),'password')
  legacy.append(code.row)

  let pairing=!native?.VerifySyncServer, verified=null, generation=0, checkProgress='', differentSpace=false, picker=null
  const canChooseProject=!!native?.ListServerProjects && !!options.onNewProject
  function discard(ticket){
    if(ticket && native?.DiscardSyncServerTicket)native.DiscardSyncServerTicket(ticket).catch(()=>{})
  }
  function invalidate(){
    generation++;checkProgress='';differentSpace=false
    clearFieldError()
    discard(verified?.ticket);verified=null
    picker?.clear();encryption.clear()
    copies.replaceChildren();projectHost.replaceChildren();picker=null
    error.textContent=''
  }
  clearCredentials=()=>{
    invalidate()
    password.input.value='';code.input.value=''
  }

  const summary=node('div','server-summary'), status=node('div','server-verified')
  status.setAttribute('role','status')
  const mark=node('span','space-glyph');mark.setAttribute('aria-hidden','true');mark.innerHTML=icon('check')
  const checkedAddress=node('p','server-address')
  const edit=action(tr('Изменить','Edit'),false,()=>{
    clearCredentials();update();address.input.focus()
  })
  summary.append(status,edit,checkedAddress)

  const hint=node('p','space-hint'),copies=node('div','server-copies')
  const projectHost=node('div','server-projects')
  const location=node('label','field',tr('Рабочая папка','Working folder')),locationInput=node('select')
  locationInput.setAttribute('aria-label',tr('Рабочая папка','Working folder'))
  locationInput.add(new Option(tr('По умолчанию','Default folder'),''))
  if(native.PickFolder)locationInput.add(new Option(tr('Выбрать папку…','Choose folder…'),'browse'))
  let customFolder='',chosenLocation=''
  locationInput.onchange=()=>{
    if(locationInput.value!=='browse'){
      if(chosenLocation!==locationInput.value)encryption.clear()
      chosenLocation=locationInput.value;update();return
    }
    locationInput.value=chosenLocation
    run(async()=>{
      const dir=await native.PickFolder(tr('Выберите папку','Choose a folder'))
      if(!dir || !box.isConnected)return
      if(chosenLocation!=='custom' || customFolder!==dir)encryption.clear()
      customFolder=dir
      locationInput.querySelector('option[value="custom"]')?.remove()
      locationInput.add(new Option(dir,'custom'),locationInput.options[1]);locationInput.value=chosenLocation='custom';update()
    },tr('Выберите папку в открывшемся окне…','Choose a folder in the system dialog…'))
  }
  location.append(locationInput)
  const defaultFolderAvailable=!!options.onNewProject
  async function destination(){
    return defaultFolderAvailable?locationInput.value==='custom'?customFolder:'':(await native.PickFolder(tr('Выберите папку','Choose a folder'))||null)
  }
  const encryption=spaceEncryptionFields(projectProtected,false,{sync:true})
  const actions=node('div','dialog-actions')
  const changeMode=action('',false,()=>{
    clearCredentials();pairing=!pairing;update()
    focusFirstField()
  })
  changeMode.className='server-method'
  const check=action('',true,verify)
  check.setAttribute('aria-live','polite')
  const join=action('',false,()=>perform(async report=>{
    const dir=await destination()
    if(dir===null || !box.isConnected)return false
    const result=await useCredential(credential=>onJoin(credential,dir,false,report))
    if(result?.savedFolder && box.isConnected){
      addCopy({folder:result.savedFolder})
      update()
      hint.textContent=tr('Копия сохранена. Чтобы открыть её, введите пароль пространства.',
        'Your copy has been saved. Enter the space password to open it.')
      return false
    }
    return result
  },tr('Открываем проект…','Opening the project…')))
  const connect=action(tr('Подключить это пространство','Connect this space'),true,()=>{
    if(encryption.validate())return perform(connectSpace,tr('Подключаем пространство…','Connecting the space…'))
  })
  async function connectSpace(){
    if(!folder){
      const dir=await destination()
      if(dir===null || !box.isConnected)return false
      folder=await useCredential(credential=>onPrepareFolder(dir,encryption.password,credential))
      if(!folder || !box.isConnected)return false
      update()
    }else if(defaultFolderAvailable && locationInput.value==='custom' && customFolder!==folder){
      if(await useCredential(onConnect)===false || !box.isConnected)return false
      if(await options.onMoveFolder(customFolder)===false || !box.isConnected)return false
      folder=customFolder;return true
    }
    return useCredential(onConnect)
  }
  function addCopy({folder,name=folderLabel(folder)}){
    if([...copies.children].some(row=>row.dataset.folder===folder))return
    const row=node('div','server-copy')
    row.dataset.folder=folder
    const open=action(tr('Открыть «{name}»','Open “{name}”',{name}),true,()=>perform(
      report=>useCredential(credential=>onJoin(credential,folder,true,report)),tr('Открываем проект…','Opening the project…')))
    open.title=folder
    const path=node('span','space-detail',folder)
    path.title=folder;path.id='server-copy-folder-'+copies.childElementCount
    open.setAttribute('aria-describedby',path.id)
    row.append(open,path);copies.append(row)
  }
  function defaultAction(){return picker?.apply || copies.querySelector('button') || (!connect.hidden?connect:!join.hidden?join:edit)}
  function focusFirstField(){
    const first=pairing?code.input:address.input.value?password.input:address.input
    first.focus()
  }
  function retryCredentials(){
    clearCredentials();update()
    requestAnimationFrame(()=>{if(box.isConnected && !verified)focusFirstField()})
  }

  async function findCopies(ticket,attempt){
    let matches
    // An unavailable library folder must not hold up opening a manually chosen folder.
    try{matches=await onFindCopies(ticket)}catch{return}
    if(!matches.length || attempt!==generation || !box.isConnected || !verified?.hasSpace)return
    const focusCopy=!box.hasAttribute('data-working') && document.activeElement===join
    for(const copy of matches)addCopy(copy)
    update()
    if(focusCopy)defaultAction().focus()
  }

  async function useCredential(callback){
    const credential=pairing?code.input.value.trim():verified?.ticket
    if(!credential)return false
    try{return await callback(credential)}
    catch(e){
      const reason=String(e?.message||e).split('|')[0]
      if(['VD_SERVER_TICKET','VD_SERVER_AUTH','VD_SERVER_CERT','VD_SERVER_CODE'].includes(reason)){
        if(box.isConnected)retryCredentials()
      }else if(reason==='VD_SERVER_SPACE' || reason==='VD_SERVER_EMPTY'){
        differentSpace=reason==='VD_SERVER_SPACE'
        if(verified)verified.hasSpace=differentSpace
        if(!differentSpace)copies.replaceChildren()
        update()
      }
      throw e
    }
  }

  async function verify(){
    if(checkProgress || pairing || verified)return
    if(!address.input.value.trim())return fieldError(address.input,tr('Введите адрес сервера.','Enter the server address.'))
    if(!password.input.value)return fieldError(password.input,tr('Введите пароль сервера.','Enter the server password.'))
    const attempt=++generation
    if(document.activeElement===check)password.input.focus({preventScroll:true})
    const submittedFrom=document.activeElement
    clearFieldError()
    checkProgress=tr('Проверяем подключение…','Checking connection…');error.textContent='';update()
    let result
    try{
      result=await native.VerifySyncServer(address.input.value.trim(),password.input.value)
      if(attempt!==generation || !box.isConnected){discard(result?.ticket);return}
      if(!result?.ticket || !result.address)throw new Error('VD_SERVER_RESPONSE')
      rememberServerAddress(result.address)
      let catalog=null
      if(canChooseProject){
        checkProgress=tr('Получаем список проектов…','Loading the project list…');update()
        catalog=await native.ListServerProjects(result.ticket)
      }
      if(attempt!==generation || !box.isConnected){discard(result.ticket);return}
      password.input.value='';verified=result
      status.replaceChildren(mark,document.createTextNode(tr('Доступ к серверу подтверждён','Server access verified')))
      checkedAddress.textContent=result.address
      if(catalog)picker=mountServerProjectPicker(projectHost,{...options,verified:result,catalog,run,clearError:()=>{error.textContent=''},close:dismiss,onTicketError:retryCredentials})
      update()
      if(picker)picker.focus()
      else{defaultAction().focus();if(result.hasSpace && onFindCopies)void findCopies(result.ticket,attempt)}
    }catch(e){
      discard(result?.ticket)
      if(attempt===generation && box.isConnected){
        const reason=String(e?.message||e).split('|')[0]
        const input=!result && (reason==='VD_SERVER_ADDRESS'?address.input:reason==='VD_SERVER_AUTH'?password.input:null)
        if(input)fieldError(input,onError(e),document.activeElement===submittedFrom)
        else error.textContent=onError(e)
      }
    }finally{
      if(attempt===generation && box.isConnected){checkProgress='';update()}
    }
  }

  function update(){
    const ready=!!verified || pairing
    credentials.hidden=pairing || !!verified;legacy.hidden=!pairing;summary.hidden=!verified
    hint.hidden=!ready
    changeMode.hidden=!native?.VerifySyncServer || !!verified
    changeMode.textContent=pairing?tr('Ввести адрес и пароль','Use address and password'):tr('Использовать код подключения','Use a pairing code')
    check.hidden=ready
    check.disabled=!!checkProgress
    check.classList.toggle('is-busy',!!checkProgress)
    const checkLabel=checkProgress || tr('Войти на сервер','Sign in to server')
    if(check.textContent!==checkLabel)check.textContent=checkLabel
    const knownCopies=copies.childElementCount
    const canConnect=!differentSpace && verified?.hasSpace!==true && (!!folder || !!onPrepareFolder)
    connect.hidden=!ready || !canConnect;join.hidden=!ready || verified?.hasSpace===false
    const hasCredential=!!verified || !!code.input.value.trim()
    connect.disabled=!hasCredential || (!folder && !native?.PickFolder && !defaultFolderAvailable)
    connect.textContent=folder && defaultFolderAvailable && locationInput.value==='custom' && customFolder!==folder
      ?tr('Подключить и перенести','Connect and move'):tr('Подключить это пространство','Connect this space')
    join.disabled=!hasCredential || (!native?.PickFolder && !defaultFolderAvailable)
    join.textContent=defaultFolderAvailable?tr('Открыть с сервера','Open from server'):
      knownCopies?tr('Выбрать другую папку…','Choose another folder…'):tr('Открыть с сервера…','Open from server…')
    join.className='button '+(canConnect || knownCopies?'secondary':'primary')
    copies.hidden=!knownCopies
    encryption.setAvailable(!picker && !connect.hidden && !folder)
    if(!canConnect && verified?.hasSpace===false){
      hint.textContent=tr('Сервер пуст. Создайте или откройте пространство в Videron, затем подключите его здесь.',
        'The server is empty. Create or open a space in Videron, then connect it here.')
    }else if(knownCopies){
      hint.textContent=knownCopies===1?tr('Рабочая копия на этом компьютере','Working copy on this computer'):
        tr('Рабочие копии на этом компьютере','Working copies on this computer')
    }else if(!canConnect){
      hint.textContent=defaultFolderAvailable?tr('Откройте проект в папке по умолчанию или укажите свою рабочую папку.',
        'Open the project in the default folder or choose your own working folder.'):
        tr('Выберите папку с рабочей копией этого пространства или пустую папку для новой копии.',
          'Choose the folder containing your working copy of this space, or an empty folder for a new copy.')
    }else if(!folder){
      hint.textContent=tr('При подключении «{name}» его карта и заметки будут отправлены на сервер.',
        'Connecting “{name}” will upload its map and notes to the server.',{name:spaceName})
    }else{
      hint.textContent=onPrepareFolder?
        tr('Пространство сохранено в папке. Нажмите «Подключить это пространство», чтобы начать синхронизацию.',
           'Your space is saved in its folder. Choose “Connect this space” to start syncing.'):
        tr('Подключите «{name}», чтобы синхронизировать карту и заметки с сервером.',
           'Connect “{name}” to sync its map and notes with the server.',{name:spaceName})
    }
    if(canConnect && folder && options.folderEncrypted===false)hint.textContent+=' '+unencryptedSyncHint()
    if(!verified){status.replaceChildren();checkedAddress.textContent=''}
    location.hidden=!ready || !!picker || !defaultFolderAvailable
    if(picker){hint.hidden=true;actions.hidden=true;copies.hidden=true}
    else actions.hidden=false
  }
  for(const input of [address.input,password.input,code.input])input.oninput=()=>{invalidate();update()}
  actions.append(changeMode,check,join,connect)
  form.append(credentials,legacy,summary,projectHost,hint,copies,location,encryption.row,error,actions);box.append(form)
  // Inputs may share a form even when their alternate sign-in method is hidden.
  form.onsubmit=e=>{e.preventDefault();(pairing || verified?defaultAction():check).click()}
  form.onkeydown=e=>{
    if(e.target.tagName==='INPUT' && e.key==='Enter' && !e.isComposing){
      e.preventDefault()
      if(e.target===address.input && address.input.value.trim() && !password.input.value){password.input.focus();return}
      const submit=pairing || verified?defaultAction():check
      submit.click()
    }
  }
  update();focusFirstField()
}

export function openSyncDevices({dialog,native,folder,address,onError,onRegistered}){
  dismissWorkspaceServer()
  const {box,error,run,close}=spaceDialog(dialog,tr('Устройства сервера','Server devices'),onError)
  box.classList.add('space-server-dialog','server-devices')
  const description=node('p','space-hint',tr('Доступ ко всем проектам на этом сервере. Отзыв остановит синхронизацию. Локальные копии останутся на устройстве.','Access covers every project on this server. Revoking stops sync and leaves local copies on the device.'))
  const content=node('div','device-content'),actions=node('div','dialog-actions')
  const refresh=action(tr('Обновить','Refresh'),false,()=>load())
  const dismiss=()=>close()
  dismissCurrent=dismiss
  const observer=new MutationObserver(()=>{
    if(box.isConnected)return
    observer.disconnect()
    if(dismissCurrent===dismiss)dismissCurrent=null
  })
  observer.observe(box.parentElement.parentElement,{childList:true})
  actions.append(refresh,action(tr('Готово','Done'),false,dismiss))
  box.append(node('p','server-address',address),description,content,error,actions)

  function signIn(){
    const form=node('form','space-passphrase')
    const help=node('p','space-hint',tr('Подтвердите пароль сервера один раз. Videron зарегистрирует этот компьютер и обновит его старые подключения к серверу.','Confirm the server password once to register this computer and upgrade its older connections to this server.'))
    const {element,input}=createPasswordField(tr('Пароль сервера','Server password'),{className:'field'})
    const submit=node('button','button primary',tr('Войти','Sign in'))
    submit.type='submit';form.autocomplete='off'
    form.append(help,element,submit)
    form.onsubmit=event=>{
      event.preventDefault()
      concealPasswordField(input)
      const password=input.value
      input.value=''
      void run(async()=>{
        await native.RegisterSyncDevice(folder,password)
        if(!box.isConnected)return
        onRegistered()
        await fetchDevices()
      },tr('Регистрируем компьютер…','Registering computer…')).then(()=>{if(input.isConnected)input.focus()})
    }
    content.replaceChildren(form)
    requestAnimationFrame(()=>{if(input.isConnected)input.focus()})
  }
  function show(devices){
    const rows=node('ul','device-list')
    for(const device of devices){
      const row=node('li','device-row'),info=node('div','device-info')
      const name=device.legacy?tr('Старые подключения и коды','Older connections and codes'):device.name+' · '+device.id.slice(0,6)
      info.append(node('strong','',name))
      if(device.lastSeen){
        const date=new Date(device.lastSeen).toLocaleString(document.documentElement.lang || undefined,{dateStyle:'short',timeStyle:'short'})
        info.append(node('span','space-detail',tr('Последний доступ · {date}','Last access · {date}',{date})))
      }
      row.append(info)
      if(device.current)row.append(node('span','device-current',tr('Этот компьютер','This computer')))
      else {
        const revoke=action(tr('Отозвать…','Revoke…'),false,()=>{
          error.textContent=''
          const prompt=node('div','device-confirm')
          prompt.append(node('p','space-hint',device.legacy
            ?tr('Все старые подключения и коды перестанут работать. На других устройствах понадобится снова войти с паролем сервера.','All shared credentials and pairing codes will stop working. Other devices will need to sign in again with the server password.')
            :tr('Отключить «{name}» от всех проектов? Для повторного входа потребуется пароль сервера.','Disconnect “{name}” from all projects? Signing in again requires the server password.',{name})))
          const cancel=action(tr('Отмена','Cancel'),false,()=>{prompt.remove();revoke.hidden=false;revoke.focus()})
          const confirm=action(tr('Отозвать доступ','Revoke access'),false,()=>run(async()=>{
            await native.RevokeSyncDevice(folder,device.id)
            if(!box.isConnected)return
            row.remove()
            await fetchDevices()
          },tr('Отзываем доступ…','Revoking access…')))
          confirm.classList.add('device-revoke')
          prompt.append(cancel,confirm)
          revoke.hidden=true;row.append(prompt);cancel.focus()
        })
        revoke.setAttribute('aria-label',tr('Отозвать доступ · {name}','Revoke access · {name}',{name}))
        row.append(revoke)
      }
      rows.append(row)
    }
    content.replaceChildren(rows)
  }
  async function fetchDevices(){
    try{
      const devices=await native.ListSyncDevices(folder)
      if(box.isConnected)show(devices)
    }catch(e){
      if(!box.isConnected)return
      if(['VD_DEVICE_RELOGIN','VD_SERVER_AUTH'].includes(String(e?.message||e).split('|')[0]))signIn()
      else throw e
    }
  }
  function load(){void run(fetchDevices,tr('Получаем список устройств…','Loading devices…'))}
  load()
}
