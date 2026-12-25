// Run from the Rust project with: node tools/measure-original.mjs
// Only the original Graph and its JS dependencies are loaded. The renderer is
// measured on the Rust prototype's geometry. This is not a running Wails client.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '../../Videron/tools/ui-check/node_modules/playwright-core/index.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const original = fileURLToPath(new URL('../../Videron/frontend/', import.meta.url));
const work = join(root, '.local', 'original-graph');
const width = 1220, height = 736, frames = 60, warmup = 10, idleMs = 2000;

// Query the current model directly rather than maintaining a second JS copy of
// the demo arrangement, radii, synthetic stress graph or camera fitting rules.
function testCases() {
    mkdirSync(work, {recursive:true});
    const env = {...process.env, CARGO_TARGET_DIR:work, CARGO_NET_OFFLINE:'true'};
    const portable = join(root, '.local', 'rust', 'bin');
    if (existsSync(portable)) {
        env.PATH = portable + delimiter + process.env.PATH;
        env.CARGO_HOME = join(root, '.local', 'cargo');
    }
    function run(cmd, args) {
        return execFileSync(cmd, args, {cwd:root,env,encoding:'utf8',maxBuffer:24*1024*1024});
    }
    const build = run('cargo', ['build','--quiet','--offline','--locked','--no-default-features','--lib','--message-format=json']);
    const reports = build.trim().split('\n').map(line=>JSON.parse(line));
    const library = name=>reports.find(r=>r.reason==='compiler-artifact' && r.target.name===name)
        .filenames.find(file=>file.endsWith('.rlib'));
    const deps = [...new Set(reports.flatMap(r=>r.filenames ?? []).map(dirname))];
    const output = join(work, process.platform==='win32'?'cases.exe':'cases');
    const source = join(work,'cases.rs');
    writeFileSync(source, `
        use serde_json::json;
        use videron_map::{Scene,p};
        fn main(){
            for (index,mut scene) in [Scene::demo(), Scene::stress(10000), Scene::stress(10000)].into_iter().enumerate() {
                if index==2 {
                    for (i,node) in scene.nodes.iter_mut().enumerate(){
                       node.pos=node.pos+p((i as f32*1.72).cos(),(i as f32*2.35).sin())*15.;
                    }
                }
                scene.fit(p(${width}., ${height}.));
                let camera = scene.camera;
                let nodes = scene.nodes.iter().map(|n| json!({
                    "id": n.id, "title":n.title, "pinned":n.pinned,
                    "x":n.pos.x,"y":n.pos.y,"r":n.r,"color":n.color,
                    "shape":format!("{:?}",n.shape).to_ascii_lowercase()
                })).collect::<Vec<_>>();
                let edges = scene.links.iter().map(|e|json!([e.a,e.b,e.manual])).collect::<Vec<_>>();
                println!("{}",json!({"displaced":index==2,"nodes":nodes, "edges":edges,
                    "camera":{"x":camera.center.x,"y":camera.center.y,"zoom":camera.zoom}}));
            }
        }
    `);
    run('rustc', ['--edition=2024', source, ...deps.flatMap(dir=>['-L','dependency='+dir]),
        '--extern','serde_json='+library('serde_json'),'--extern','videron_map='+library('videron_map'),'-o',output]);
    return run(output, []).trim().split('\n').map(line=>JSON.parse(line));
}

async function loadGraph(page, data) {
    // Fulfill all scripts in memory. There is no HTTP listener, application
    // bootstrap, connection to the user's browser, or access to saved notes.
    const origin='https://graph.invalid';
    await page.route('**/*', route => {
        const url = new URL(route.request().url());
        if (url.origin!==origin) return route.abort();
        if (url.pathname==='/') return route.fulfill({
            contentType:'text/html; charset=utf-8',
            headers:{'Cross-Origin-Opener-Policy':'same-origin','Cross-Origin-Embedder-Policy':'require-corp'},
            body:'<!doctype html><html data-theme="dark"><body style="margin:0"><canvas style="display:block;width:100vw;height:100vh"></canvas>'
        });
        if (!/^\/(?:[\w-]+\/)*[\w-]+\.js$/.test(url.pathname) || url.pathname==='/app.js') return route.abort();
        return route.fulfill({contentType:'text/javascript; charset=utf-8',
            body:readFileSync(join(original,url.pathname.slice(1)))});
    });
    await page.goto(origin+'/');
    return await page.evaluate(async ({nodes,edges,camera})=>{
        const {Graph}=await import('/graph.js');
        const graph=new Graph(document.querySelector('canvas'));
        const colors=['#c0adf2','#93b8eb','#91cfbd','#efbc94'];
        const notes=nodes.map(n=>({...n,links:[],tags:[],appearance:{shape:n.shape,color:colors[n.color]}}));
        edges.forEach(([a,b,manual],i)=>{
            if (manual) notes[a].links.push(notes[b].id);
            else { notes[a].tags.push('t'+i); notes[b].tags.push('t'+i); }
        });
        graph.setData(notes,[]);
        // Disable the solver without using manualLayout, which would hide edges.
        graph.remaining=0;
        for (const n of graph.nodes.values()) n.r=nodes[n.index].r;
        graph.restoreCamera(camera);
        const all=new Set(edges.map(([a,b,m])=>[Math.min(a,b),Math.max(a,b),m].join('/')));
        for (const {a,b,manual} of graph.edges) {
            if (!all.delete([Math.min(a.index,b.index),Math.max(a.index,b.index),manual].join('/')))
                throw Error('Unexpected original graph edge');
        }
        if (all.size || graph.nodes.size!==nodes.length || !graph.view.links || graph.view.manualLayout)
            throw Error('Unexpected original graph topology');
        let draws=0;
        const draw=graph.draw.bind(graph);
        graph.draw=()=>{ draws++; draw(); };
        const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve));
        window.frameCount=()=>draws;
        window.series=async (pan,samples,count)=>{
            const elapsed=[];
            const before=draws;
            for(let i=0;i<samples;i++){
                await frame();
                const start=performance.now();
                const angle=2*Math.PI*i/count;
                graph.camera.x=camera.x+(pan?48*Math.cos(angle)/camera.zoom:0);
                graph.camera.y=camera.y+(pan?24*Math.sin(angle)/camera.zoom:0);
                graph.draw();
                elapsed.push(performance.now()-start);
            }
            if (draws-before!==samples) throw Error('Unexpected spontaneous map redraw');
            return elapsed;
        };
        await document.fonts.ready;
        for (let i=0;i<4;i++) await frame();
        return {nodes:graph.nodes.size,edges:graph.edges.length,camera,canvas:[graph.canvas.width,graph.canvas.height]};
    },data);
}

async function measure(browser, data) {
    const page=await browser.newPage({viewport:{width,height},deviceScaleFactor:1,colorScheme:'dark',
        offline:true,serviceWorkers:'block'});
    const errors=[];
    page.on('pageerror',e=>errors.push(String(e)));
    try {
        const info=await loadGraph(page,data);
        assert.deepEqual(info.canvas,[width,height]);
        const dev=await page.context().newCDPSession(page);
        await dev.send('Performance.enable',{timeDomain:'threadTicks'});
        const cpu=async ()=>(await dev.send('Performance.getMetrics')).metrics.find(m=>m.name==='ThreadTime').value;
        const idle=await page.evaluate(async ms=>{
            const before=window.frameCount(),start=performance.now();
            await new Promise(resolve=>setTimeout(resolve,ms));
            return {elapsedMs:performance.now()-start,redraws:window.frameCount()-before};
        },idleMs);
        const sample=async pan=>{
            const invoke=n=>page.evaluate(([pan,n,count])=>window.series(pan,n,count),[pan,n,frames]);
            await invoke(warmup);
            const start=await cpu();
            const durations=await invoke(frames);
            const threadMs=(await cpu()-start)*1000;
            durations.sort((a,b)=>a-b);
            const percentile=p=>durations[Math.ceil(p*frames)-1];
            return {drawWallMedianMs:(durations[frames/2-1]+durations[frames/2])*0.5,drawWallP95Ms:percentile(.95),
                rendererThreadMeanMsPerFrame:threadMs/frames};
        };
        const result={...info,displaced:data.displaced,idle,static:await sample(false),pan:await sample(true)};
        assert.deepEqual(errors,[]);
        return result;
    } finally {await page.close();}
}

const cases=testCases();
const browser=await chromium.launch({headless:true,args:['--disable-background-networking','--disable-component-update']});
try {
    const results=[];
    for(const data of cases)results.push(await measure(browser,data));
    console.log(JSON.stringify({
        engine:'Original Videron Graph.draw, headless Chromium '+browser.version(),cpu:cpus()[0].model,
        width,height,frames,warmup,idleMs,pan:'ellipse 48 × 24 px around fitted centre, one turn',
        limits:['Graph canvas with frozen layout, no app shell, storage, IPC, or network.',
            'Wall time covers synchronous JS draw submission only. No forced GPU readback, display latency, or FPS.',
            'CDP ThreadTime includes renderer main-thread and scheduling work outside Graph.draw. Other threads excluded.',
            'Idle counts unsolicited Graph.draw calls only. No measurement of compositor, system I/O, or Windows WebView2.'],
        results
    },(_,v)=>typeof v==='number'?Number(v.toFixed(5)):v,2));
} finally { await browser.close(); }
