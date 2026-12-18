import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const quickVoiceUXCases = {
  async 'map.quick-voice-ux'({page, seed, openNote}) {
    for (const [theme,lang] of [['light','en'],['dark','ru']]) {
      const ru = lang==='ru';
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[{id:'quick',title:'Inbox',type:'quick',body:[],plain:'',
        x:0,y:0,tags:[],links:[],pinned:true}]});
      await selectLanguage(page,lang);
      await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,theme);
      await page.evaluate(lang=>{
        localStorage.setItem('videron.voice.v1',JSON.stringify({model:'live',language:lang}));
        Object.defineProperty(navigator,'platform',{configurable:true,value:'MacIntel'});
        const probe = window.quickVoiceProbe = {allow:false,frames:0,ends:0};
        const pcm = btoa('\x00\x10'.repeat(1920)); // 120 ms of synthetic PCM16.
        // The real mapper, recorder adapter, streaming queue and composer run.
        // Only permissions, the audio device and the recognizer are simulated.
        window.go={main:{App:{
          VoiceStatus(){},PrepareVoice(){},TranscribeVoice(){},PrepareVoiceStream(){},
          VoiceStreamStatus:async()=>({supported:true,ready:true}),
          StartVoiceStream:async()=>1, CancelVoiceStream:async()=>{},
          NativeVoiceDevices:async()=>[],
          AuthorizeNativeVoice:async()=>{if(!probe.allow) throw Error('VOICE_PERMISSION');},
          StartNativeVoice:()=>new Promise(resolve=>{probe.start=()=>resolve({id:1,label:'Test input',sampleRate:16000});}),
          ReadNativeVoice:async()=>probe.frames++===0 ? {pcm} : {},
          FinishNativeVoice:async()=>({}), StopNativeVoice:async()=>{},
          PushVoiceStream:async(id,chunk)=>{
            probe.audioBytes = atob(chunk).length;
            return {partial:'Provisional words '.repeat(40)+'latest words'};
          },
          FinishVoiceStream:()=>new Promise(resolve=>{probe.ends++;probe.finish=()=>resolve({text:'final words'});}),
        }}};
      },lang);
      const graph=await page.locator('#graph').boundingBox();
      await page.mouse.move(graph.x+graph.width/2,graph.y+graph.height/2);
      await page.locator('.map-quick-entry').click();
      const panel=page.locator('.quick-capture'), input=panel.locator('textarea'), save=panel.locator('[type=submit]');
      await input.fill('My draft');
      const btn=label=>panel.getByRole('button',{name:label,exact:true});
      const mic=btn(ru?'Диктовать':'Dictate');
      assert.equal((await mic.innerText()).trim(),await mic.getAttribute('aria-label'));
      await mic.press('Enter');
      const error=panel.locator('.quick-capture-voice.is-error');
      await error.waitFor();
      assert.match(await error.innerText(),ru?/настройках системы/:/system settings/);
      assert.equal(await input.inputValue(),'My draft');
      assert.ok(await save.isEnabled());

      await page.evaluate(()=>{window.quickVoiceProbe.allow=true;});
      await btn(ru?'Повторить диктовку':'Retry dictation').press('Enter');
      await panel.getByText(ru?'Включаем микрофон…':'Starting the microphone…',{exact:true}).waitFor();
      await page.waitForFunction(()=>!!window.quickVoiceProbe.start);
      await page.evaluate(()=>window.quickVoiceProbe.start());
      await panel.getByText(ru?'Запись · Test input':'Recording · Test input',{exact:true}).waitFor();
      const partial=panel.getByText(/latest words$/);
      await partial.waitFor();
      assert.ok(await partial.evaluate(text=>text.scrollHeight>text.clientHeight+1 &&
        Math.abs(text.scrollHeight-text.scrollTop-text.clientHeight)<=1),
        'The newest provisional words remain visible at the end of a long phrase');
      assert.ok(await panel.getByText(ru?'Предпросмотр':'Preview',{exact:true}).isVisible());
      assert.equal(await input.inputValue(),'My draft','A partial is not a saved entry');
      assert.ok(await page.evaluate(()=>window.quickVoiceProbe.audioBytes>0));
      const stop=btn(ru?'Остановить':'Stop dictation');
      assert.equal((await stop.innerText()).trim(),await stop.getAttribute('aria-label'));
      await stop.press('Space');
      await panel.getByText(ru?'Распознаём речь…':'Transcribing speech…',{exact:true}).waitFor();
      // Saving after manually stopping must join the outstanding final request.
      assert.ok(await save.isEnabled());
      await input.press((await save.getAttribute('aria-keyshortcuts')).split(' ')[0]);
      assert.ok(await save.isDisabled());
      await page.waitForFunction(()=>!!window.quickVoiceProbe.finish);
      await page.evaluate(()=>window.quickVoiceProbe.finish());
      await panel.waitFor({state:'detached'});
      assert.equal(await page.evaluate(()=>window.quickVoiceProbe.ends),1);
      await openNote('quick');
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['My draft final words']);

      // Start directly with the map microphone, cancel an in-flight final,
      // and type another entry. A late reply must not cross that boundary.
      await page.locator('.ve-quick-editor .ve-head button').first().click();
      await page.evaluate(()=>{delete window.quickVoiceProbe.start;delete window.quickVoiceProbe.finish;});
      await page.mouse.move(graph.x+graph.width/2,graph.y+graph.height/2);
      await page.locator('.map-quick-dictate').click();
      await page.waitForFunction(()=>!!window.quickVoiceProbe.start);
      await page.evaluate(()=>window.quickVoiceProbe.start());
      await input.fill('Keep this');
      await stop.click();
      await page.waitForFunction(()=>!!window.quickVoiceProbe.finish);
      await input.press('Escape');
      await mic.waitFor();
      assert.equal(await input.inputValue(),'Keep this');
      await page.evaluate(()=>window.quickVoiceProbe.finish());
      await save.click();
      await panel.waitFor({state:'detached'});
      await openNote('quick');
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['Keep this','My draft final words']);
    }
  }
};
