import {tr} from './i18n.js'

let nextField=0

function setVisibility(input,visible) {
  const control=input.nextElementSibling
  input.type=visible?'text':'password'
  control.setAttribute('aria-pressed',String(visible))
  control.title=visible?tr('Скрыть пароль','Hide password'):tr('Показать пароль','Show password')
}

export function concealPasswordField(input) {
  if(input.type==='text' && input.hasAttribute('data-vault-secret'))setVisibility(input,false)
}

export function createPasswordField(caption,{className='vault-field',name,autocomplete='off',required=true}={}) {
  const element=document.createElement('div')
  element.className=className+' vault-password-field'
  const label=document.createElement('label'),wrap=document.createElement('div')
  const input=document.createElement('input'),toggle=document.createElement('button')
  input.id='vault-secret-'+(++nextField)
  input.name=name || input.id
  input.type='password'
  input.autocomplete=autocomplete
  input.spellcheck=false
  input.autocapitalize='none'
  input.required=required
  input.dataset.vaultSecret=''
  label.htmlFor=input.id
  label.id=input.id+'-label'
  label.textContent=caption
  wrap.className='vault-password-control'
  toggle.type='button'
  toggle.className='icon-button vault-show-password'
  toggle.setAttribute('aria-label',tr('Показать пароль','Show password'))
  toggle.setAttribute('aria-describedby',label.id)
  toggle.setAttribute('aria-controls',input.id)
  toggle.innerHTML='<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/><path class="vault-eye-slash" d="m3 3 18 18"/></svg>'
  toggle.onclick=()=>setVisibility(input,input.type==='password')
  const conceal=()=>concealPasswordField(input)
  element.addEventListener('focusout',event=>{if(!element.contains(event.relatedTarget))conceal()})
  wrap.append(input,toggle)
  element.append(label,wrap)
  setVisibility(input,false)
  return {element,input,conceal}
}
