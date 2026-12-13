import {tr} from './i18n.js';

// Keep the scope of the operation visible before the user chooses a password.
// The server may have no access to backups made by the administrator.
export function serverProtectionDetail(name,server,{mode,count}={}){
  if(!Number.isSafeInteger(count) || count<0 || (mode!=='managed' && (mode!=='none' || count!==0)))
    throw new Error('VD_SERVER_PROTECTION_UNSUPPORTED');
  const scope=tr('Карта, заметки и история «{name}» будут зашифрованы здесь и на {server}. Название проекта останется видимым.',
    'The map, notes and history of “{name}” will be encrypted here and on {server}. The project name stays visible.',{name,server});
  let backups;
  if(mode==='none'){
    backups=tr('Сервер не нашёл копий, которые можно зашифровать. Внешние копии могут остаться без защиты.',
      'The server found no backups it can encrypt. External copies may remain unencrypted.');
  }else{
    if(count===0)backups=tr('Videron Sync не нашёл резервных копий этого пространства.',
      'Videron Sync found no managed backups of this space.');
    else if(count===1)backups=tr('Videron Sync также зашифрует это пространство в 1 резервной копии.',
      'Videron Sync will also encrypt this space in 1 managed backup.');
    else backups=tr('Videron Sync также зашифрует это пространство во всех найденных резервных копиях ({count}).',
      'Videron Sync will also encrypt this space in {count} managed backups.',{count});
    backups+=' '+tr('Внешние копии не изменятся.','External copies stay unchanged.');
  }
  return [scope,backups,tr('Введите этот пароль и на других компьютерах.','Enter this password on your other computers too.')].join(' ');
}

export function serverProtectionResult(policy,count){
  if(policy==='managed' && count===0)return tr('Пространство и история зашифрованы. Videron Sync не нашёл резервных копий этого пространства.',
    'Space and history encrypted. Videron Sync found no managed backups of this space.');
  if(policy==='managed' && count>0)return tr('Пространство, история и данные в резервных копиях Videron Sync зашифрованы.',
    'Space, history and data in Videron Sync backups encrypted.');
  if(policy==='none')return tr('Пространство и история зашифрованы. Внешние копии могут остаться без защиты.',
    'Space and history encrypted. External copies may remain unencrypted.');
  return tr('Рабочая копия и её история зашифрованы на этом компьютере.','This working copy and its history are encrypted on this computer.');
}
