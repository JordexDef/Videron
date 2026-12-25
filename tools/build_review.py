"""Build the offline, read-only catalogue of original Videron behaviour."""
import re
from html import escape
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
AUDIT = ROOT / "docs" / "audit"
ENTRY = re.compile(r"^- `([A-Z][A-Z0-9]*-\d+)`\s+(.+)$")


PARTIAL = re.compile(r"^(?:\*\*)?Частично\b")


def progress_text(text):
    # Links in the port journal resolve from docs/, while review.html is at the root.
    return re.sub(r'\[([^\[\]<>]+)\]\(\.\./((?:src|tests|tools|fixtures)/[\w/.-]+)\)',
                  lambda m: f'<a href="{m[2]}">{m[1]}</a>' if '..' not in m[2] else m[0],
                  inline(text))


def inline(s):
    safe = escape(s)
    return re.sub(r"`([^`]+)`|\*\*(.+?)\*\*", lambda m:
                  f"<code>{m[1]}</code>" if m[1] else f"<strong>{m[2]}</strong>", safe)


def title(s):
    return escape(re.sub(r"^\d+[.)]\s*", "", s.lstrip("# ").strip()))


def read_chapter(file, ids, progress):
    heading, *lines = file.read_text(encoding="utf-8-sig").splitlines()
    sections = []
    notes = []
    count = 0
    for line in lines:
        if line.startswith("## "):
            sections.append((title(line), [], []))
        elif match := ENTRY.fullmatch(line.strip()):
            key, text = match.groups()
            if key in ids:
                raise ValueError(f"{file.name}: duplicate {key}")
            ids.add(key)
            count += 1
            if not sections:
                sections.append(("Обзор", [], []))
            action, arrow, result = text.partition(" → ")
            parts = (f"<div>{inline(action)}</div> <div>{inline(result)}</div>" if arrow
                     else f'<div class="full">{inline(text)}</div>')
            if key in progress:
                partial = ' data-partial' if PARTIAL.match(progress[key]) else ''
                parts += f'<p class="progress"{partial}><b>Прототип Rust</b> · {progress_text(progress[key])}</p>'
            sections[-1][2].append(
                f'<li id="{key}"><a href="#{key}" title="Ссылка на пункт">{key}</a> {parts}</li>')
        elif line.strip():
            if line.startswith("- `") and re.match(r"- `[A-Z]+-\d+", line):
                raise ValueError(f"{file}: malformed ID {line[:30]}")
            (sections[-1][1] if sections else notes).append(f"<p>{inline(line)}</p>")
    chunks = []
    for name, references, rows in sections:
        if not rows:
            notes.extend(references)
            continue
        evidence = ('<details><summary>Источники и пояснения</summary>' +
                    ''.join(references) + '</details>' if references else '')
        chunks.append(f'<section><h3>{name}</h3>{evidence}<ul>{"".join(rows)}</ul></section>')
    number = escape(file.name[:2])
    name = title(heading)
    context = ('<details><summary>О главе</summary>' + ''.join(notes) + '</details>' if notes else '')
    article = f"""<article data-chapter="{number}">
    <header><h2>{name}</h2><a href="docs/audit/{escape(file.name)}">Глава .md ↗</a></header>
    {context}{''.join(chunks)}</article>"""
    return number, name, count, article


def chapter_button(number, name, count):
    selected = "false" if number else "true"
    return (f'<button data-chapter="{number}" aria-pressed="{selected}">'
            f'<span>{number or "∑"}</span><span>{name}</span><b>{count}</b></button>')


def main():
    ids = set()
    progress = {}
    for line in (ROOT / "docs" / "port.ru.md").read_text(encoding="utf-8-sig").splitlines():
        if match := ENTRY.fullmatch(line.strip()):
            key, text = match.groups()
            if key in progress:
                raise ValueError(f"duplicate progress ID {key}")
            progress[key] = text
    chapters = [read_chapter(file, ids, progress) for file in sorted(AUDIT.glob("0*.ru.md"))]
    if unknown := progress.keys() - ids:
        raise ValueError(f"unknown progress IDs {unknown}")
    if not ids:
        raise ValueError("No audit entries found")
    buttons = [chapter_button("", "Все главы", len(ids))]
    options = ['<option value="">Все главы</option>']
    articles = []
    for number, name, count, article in chapters:
        buttons.append(chapter_button(number, name, count))
        options.append(f'<option value="{number}">{number} · {name}</option>')
        articles.append(article)
    links = []
    for file in sorted(AUDIT.glob("[A-Z]-*.md")):
        with file.open(encoding="utf-8-sig") as src:
            name = title(src.readline())
        links.append(f'<a href="docs/audit/{escape(file.name)}"><span>{file.stem[0]}</span>{name} ↗</a>')
    values = {"buttons": "".join(buttons), "options": "".join(options), "total": str(len(ids)),
              "partial": str(sum(bool(PARTIAL.match(t)) for t in progress.values())),
              "marked": str(len(progress)), "unmarked": str(len(ids)-len(progress)),
              "links": "".join(links), "articles": "\n".join(articles)}
    page = re.sub(r"@@(\w+)@@", lambda m: values[m[1]], TEMPLATE)
    (ROOT / "review.html").write_text(page, encoding="utf-8")
    print(f"{len(ids)} unique IDs in {len(chapters)} chapters, {len(links)} appendices")


TEMPLATE = r"""<!doctype html>
<html lang="ru">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>Videron · Ревизия функций</title>
<style>
:root {color-scheme:light;--bg:#fff;--rail:#f7f8fa;--line:#e4e6eb;--ink:#1d2129;--soft:#565f70;--accent:#305ead;--active:#e7efff;--hover:#f1f3f6}
:root[data-theme=dark]{color-scheme:dark;--bg:#171819;--rail:#1c1d1f;--line:#333539;--ink:#f2f3f5;--soft:#acb3be;--accent:#a1c3ff;--active:#24334c;--hover:#282a2d}
*{box-sizing:border-box}
[hidden]{display:none!important}
body{margin:0;color:var(--ink);background:var(--bg);font:15px/1.53 system-ui,sans-serif}
button,input,select{font:inherit;color:inherit;background:transparent;border:0;min-width:0}
button,summary,select{cursor:pointer}
a{color:var(--accent);text-decoration:none}
a:hover,summary:hover{text-decoration:underline}
button:hover,aside a:hover,li:hover{background:var(--hover)}
button,a,summary{border-radius:6px}
:focus-visible{outline:2px solid var(--accent);outline-offset:1px}
body{display:grid;grid-template-columns:clamp(265px,23vw,324px) minmax(0,1fr)}
aside{background:var(--rail);border-right:1px solid var(--line);position:sticky;top:0;height:100dvh;overflow:auto;padding:21px 14px}
.brand,header,.bar,label,.columns,.stat{display:flex;align-items:center;gap:12px}
.brand{font-size:21px;font-weight:650;letter-spacing:-.7px;padding:0 10px 24px}
.brand svg{color:var(--accent)}
nav button,aside a{display:grid;width:100%;text-align:left;gap:10px;align-items:baseline;grid-template-columns:20px auto 1fr;padding:9px 10px;font-size:13px;line-height:1.43}
nav button[aria-pressed=true]{color:var(--accent);background:var(--active);font-weight:600}
nav button span:first-child, aside a span,nav b{font:12px ui-monospace,monospace;color:var(--soft)}
nav b{justify-self:end}
aside a{grid-template-columns:20px auto;color:var(--ink)}
summary,.stat,.columns,.tag,header a{color:var(--soft);font-size:13px}
aside summary,.tag,.columns{font-size:11px;text-transform:uppercase;letter-spacing:1.25px;font-weight:650}
aside summary,.tag{padding:7px 10px}
aside details{padding-top:16px;border-top:1px solid var(--line);margin-top:20px}
main{width:100%;max-width:1260px;margin:0 auto;padding:30px clamp(19px,4vw,70px) 25vh}
h1,h2,h3,p{margin:0}
h1{font-size:clamp(25px,3vw,34px);letter-spacing:-1.1px;line-height:1.24}
main>p{color:var(--soft);margin-top:7px;font-size:14px}
.tools{position:sticky;top:0;background:var(--bg);padding:19px 0 11px;z-index:2;border-bottom:1px solid var(--line)}
.bar{gap:9px}
label,.bar button,select{border:1px solid var(--line);border-radius:8px;height:42px}
label{background:var(--rail);flex:1;padding:0 12px;color:var(--soft);min-width:0}
label:focus-within{border-color:var(--accent)}
input{flex:1;color:var(--ink);outline:0!important}
input::placeholder{color:var(--soft)}
kbd{font-size:12px;border:1px solid var(--line);padding:1px 6px;border-radius:4px}
.bar button{padding:0 13px;font-size:13px}
select{display:none}
.stat{justify-content:space-between;margin-top:10px;font-variant-numeric:tabular-nums}
.stat button{color:var(--accent);padding:2px 6px}
header{margin-top:30px;justify-content:space-between}
header a{white-space:nowrap}
h2{font-size:22px;letter-spacing:-.55px;line-height:1.3}
h3{font-size:16px;font-weight:620;letter-spacing:-.15px}
section{margin-top:28px}
main details{margin-top:5px}
main details p{margin:6px 0 0;padding:10px 14px;background:var(--rail);font-size:13px;overflow-wrap:anywhere;border-radius:7px}
ul{list-style:none;padding:0;margin:13px 0 0}
li,.columns{display:grid;grid-template-columns:78px minmax(0,1fr) minmax(0,1.7fr);padding:13px 9px;gap:17px}
li{border-top:1px solid var(--line);align-items:start;scroll-margin-top:155px;overflow-wrap:anywhere;font-size:14px}
li a{font:12px/1.8 ui-monospace,Consolas,monospace}
li>div:first-of-type{font-weight:540}
li>div+div{color:var(--soft)}
li:target{background:var(--active);box-shadow:inset 3px 0 var(--accent)}
code{font: .92em ui-monospace,Consolas,monospace}
.full,.progress{grid-column:2/-1}
.progress{background:var(--active);border-radius:8px;padding:8px 11px;font-size:13px;margin-top:3px}
.progress b{color:var(--accent)}
.coverage{display:flex;flex-wrap:wrap;gap:6px;margin-top:12px}
.coverage button{font-size:13px;padding:5px 10px;color:var(--accent);border:1px solid var(--line)}
.coverage button[aria-pressed=true]{background:var(--active);border-color:var(--accent)}
.stat{flex-wrap:wrap}
.columns{padding-block:8px 0}
#empty{text-align:center;padding:70px 0}
@media(max-width:980px){
 body{display:block}
 aside{position:static;height:auto;padding:10px 16px;display:grid;grid-template-columns:1fr auto;align-items:start;border:0;border-bottom:1px solid var(--line)}
 .brand{padding:0}nav,.tag{display:none}aside details{padding:0;margin:0;border:0}aside details[open]{grid-column:1/-1}
 select{display:block;background:var(--rail);width:100%;height:34px;font-size:13px;padding:0 6px;margin-top:8px}
 li{scroll-margin-top:203px}
}
@media(max-width:650px){
 main{padding-top:21px}.columns,kbd{display:none}li{display:block;padding:12px 6px}li>div+div{margin-top:5px}
 .bar button{padding:0 8px}h2{font-size:19px}input{font-size:14px}label{gap:6px;padding:0 6px}
}
</style>
<body>
<aside>
<div class="brand"><svg width="29" height="29" viewBox="0 0 32 32" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M7 10l8 13 10-16"/><circle cx="7" cy="10" r="4" fill="var(--rail)"/><circle cx="15" cy="23" r="5" fill="var(--rail)"/><circle cx="25" cy="7" r="3" fill="var(--rail)"/></svg>Videron</div>
<div class="tag">Главы</div><nav aria-label="Главы">@@buttons@@</nav>
<details open id="refs"><summary>Приложения</summary>@@links@@</details>
</aside>
<main>
<h1>Ревизия функций</h1>
<p>Поведение исходного Videron по коду и документации. У пунктов, которые уже начали переносить, есть пометки о проверках и ограничениях.</p>
<div class="coverage" role="group" aria-label="Пометки о переносе">
<button id="all" aria-pressed="true">Все · @@total@@</button>
<button id="prototype" aria-pressed="false">С пометкой · @@marked@@</button>
<button id="partial" aria-pressed="false">Частично · @@partial@@</button>
<button id="pending" aria-pressed="false">Без пометки · @@unmarked@@</button>
</div>
<div class="tools">
<div class="bar"><label><svg width="17" height="17" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.7" viewBox="0 0 20 20"><circle cx="8" cy="8" r="6"/><path d="M12 12l6 6"/></svg><input id="query" type="search" aria-label="Поиск по тексту и ID" placeholder="Поиск по тексту или ID" autocomplete="off" spellcheck="false"><kbd>/</kbd></label><button id="theme" title="Сменить тему">Тема</button></div>
<select id="chapter" aria-label="Глава">@@options@@</select>
<div class="stat"><span role="status" id="counter">Показано @@total@@ из @@total@@</span><button hidden id="reset">Сбросить фильтры</button></div>
<div class="columns" aria-hidden="true"><span>ID</span><span>Действие</span><span>Результат</span></div>
</div>
<p hidden id="empty">Совпадений нет. Измените запрос или сбросьте фильтры.</p>
@@articles@@
</main>
<script>
"use strict";
const $=s=>document.querySelector(s), query=$("#query"), chapter=$("#chapter"), reset=$("#reset");
const coverageButtons=Array.from(document.querySelectorAll(".coverage button"));
let coverage="all";
function setCoverage(mode){
 coverage=mode;
 coverageButtons.forEach(b=>b.setAttribute("aria-pressed",String(b.id===mode)));
}
coverageButtons.forEach(b=>b.onclick=()=>{setCoverage(b.id);change()});
const scheme=matchMedia("(prefers-color-scheme: dark)");
let manual=false;
function setTheme(dark){
 document.documentElement.dataset.theme=dark?"dark":"light";
 $("#theme").textContent=dark?"☾ Тёмная":"☼ Светлая";
}
setTheme(scheme.matches);
scheme.onchange=()=>{if(!manual)setTheme(scheme.matches)};
$("#theme").onclick=()=>{manual=true;setTheme(document.documentElement.dataset.theme!=="dark")};
const compact=matchMedia("(max-width:980px)");
function updateRail(){ $("#refs").open=!compact.matches }
updateRail();
compact.onchange=updateRail;
const norm=s=>s.toLowerCase().replaceAll("ё","е").replace(/\s+/g," ").trim();
const chapters=Array.from(document.querySelectorAll("article"),el=>({
 el, id:el.dataset.chapter, sections:Array.from(el.querySelectorAll("section"),s=>({
  s, rows:Array.from(s.querySelectorAll("li"),row=>({
   row,progress:row.querySelector(".progress"),text:norm(row.textContent+" "+s.querySelector("h3").textContent)
  }))
 }))
}));
const buttons=Array.from(document.querySelectorAll("nav button"));
function filter(){
 const q=norm(query.value), words=q?q.split(" "):[], counts={"":0};
 let visible=0;
 for(const {el,id,sections} of chapters){
  const show=!chapter.value||chapter.value===id;
  let n=0;
  for(const {s,rows} of sections){
   let hits=0;
   for(const {row,text,progress} of rows){
    const included=coverage==="all" || (coverage==="partial"
     ? progress?.hasAttribute("data-partial")
     : Boolean(progress)===(coverage==="prototype"));
    const match=Boolean(included)&&words.every(word=>text.includes(word));
    if(match)hits++;
    if(show&&row.hidden===match)row.hidden=!match;
   }
   if(show)s.hidden=!hits;
   n+=hits;
  }
  counts[id]=n;counts[""]+=n;
  if(show)visible+=n;
  el.hidden=!show||!n;
 }
 buttons.forEach(b=>{
  b.setAttribute("aria-pressed",String(chapter.value===b.dataset.chapter));
  b.querySelector("b").textContent=counts[b.dataset.chapter];
 });
 $("#counter").textContent="Показано "+visible+" из @@total@@";
 reset.hidden=!q&&!chapter.value&&coverage==="all";
 $("#empty").hidden=visible>0;
}
function change(){
 if(location.hash)history.replaceState(null,"",location.href.split("#")[0]);
 filter();window.scrollTo(0,0);
}
query.oninput=chapter.onchange=change;
buttons.forEach(b=>b.onclick=()=>{chapter.value=b.dataset.chapter;change()});
reset.onclick=()=>{setCoverage("all");query.value=chapter.value="";change();query.focus({preventScroll:true})};
document.addEventListener("keydown",ev=>{
 if(ev.ctrlKey||ev.altKey||ev.metaKey)return;
 if(ev.key==="/"&&ev.target!==query){ev.preventDefault();query.focus();query.select()}
 if(ev.key==="Escape"&&ev.target===query){ev.preventDefault();if(query.value){query.value="";change()}else query.blur()}
});
function reveal(){
 const target=document.getElementById(location.hash.slice(1).toUpperCase());
 if(!target||target.tagName!=="LI")return;
 if(target.closest("[hidden]")){setCoverage("all");query.value=chapter.value="";filter()}
 target.scrollIntoView({block:"start"});
}
window.addEventListener("hashchange",reveal);
filter();reveal();
</script>
</body></html>
"""

if __name__ == "__main__":
    main()
