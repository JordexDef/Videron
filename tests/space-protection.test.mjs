import test from 'node:test';
import assert from 'node:assert/strict';
import {setLanguage} from '../frontend/i18n.js';
import {serverProtectionDetail, serverProtectionResult} from '../frontend/space-protection.js';

test('confirmation and success distinguish managed server backups from external copies',()=>{
  for(const [language,managed,external,none,local] of [
    ['ru',/Videron Sync/,/Внешние копии не изменятся/,/Внешние копии могут остаться без защиты/,/на этом компьютере/],
    ['en',/Videron Sync/,/External copies stay unchanged/,/External copies may remain unencrypted/,/on this computer/],
  ]){
    setLanguage(language);
    const managedText=serverProtectionDetail('Space A','server.test',{mode:'managed',count:2});
    assert.match(managedText,/Space A/);
    assert.match(managedText,/server\.test/);
    assert.match(managedText,managed);
    assert.match(managedText,/2/);
    assert.match(managedText,external);
    assert.match(serverProtectionDetail('Space A','server.test',{mode:'managed',count:1}),/1 (резервной копии|managed backup)\./);
    const empty=language==='ru'?/не нашёл резервных копий/:/no managed backups/;
    assert.match(serverProtectionDetail('Space A','server.test',{mode:'managed',count:0}),empty);
    assert.match(serverProtectionResult('managed',0),empty);
    assert.match(serverProtectionResult('managed',2),managed);
    assert.match(serverProtectionDetail('Space A','server.test',{mode:'none',count:0}),none);
    assert.match(serverProtectionResult('none'),none);
    assert.match(serverProtectionResult(undefined),local);
    assert.doesNotMatch(serverProtectionResult(undefined),managed);
    for(const policy of [undefined,{mode:'managed'},{mode:'managed',count:-1},{mode:'none',count:2}]){
      assert.throws(()=>serverProtectionDetail('Space A','server.test',policy),/VD_SERVER_PROTECTION_UNSUPPORTED/);
    }
  }
});
