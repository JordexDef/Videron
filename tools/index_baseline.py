"""Rebuild the migration evidence from a local Videron checkout, without opening user libraries."""
import argparse
import collections
import hashlib
import json
from pathlib import Path
import re
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs" / "audit"
OUT.mkdir(exist_ok=True, parents=True)
parser = argparse.ArgumentParser()
parser.add_argument("source", nargs="?", type=Path, default=ROOT.parent / "Videron")
BASE = parser.parse_args().source.resolve()
def git(*args):
    return subprocess.check_output(["git", "-C", str(BASE), *args]).decode("utf-8-sig")

def digest(data):
    return hashlib.sha256(data).hexdigest()

def save(name, value):
    (OUT / name).write_text(value.rstrip() + "\n", encoding="utf-8", newline="\n")

def display(value):
    return str(value).replace('|', '\\|').replace('\n', ' ')

def table(title, description, headings, rows):
    return '\n'.join(['# '+title, '', description, '', '| '+' | '.join(headings)+' |',
                      '| '+' | '.join(['---']*len(headings))+' |']+
                     ['| '+' | '.join(map(display, row))+' |' for row in rows])

def numbered(title, note, rows):
    return '\n'.join(['# '+title, '', note, ''] + rows)

head = git("rev-parse","HEAD").strip()
files = sorted(git("ls-files","-c","-o","--exclude-standard","-z").strip('\0').split('\0'))
changes = set(git("diff","--name-only","HEAD").splitlines()+git("ls-files","-o","--exclude-standard").splitlines())
catalog, cases, evidence, methods, tests, commands, motion, entries = [], [], [], [], [], [], [], []
for name in files:
    if name.startswith(('output/','build/bin/','dev/')) or not (BASE/name).is_file():
        continue
    if not name.endswith(('.go','.c','.h','.m','.js','.css','.html','.mjs','.json','.md','.sh','.yml','.mod','.sum','.ps1','.svg')):
        continue
    data = (BASE/name).read_bytes()
    text = data.decode('utf-8-sig').replace('\r\n','\n')
    evidence.append([name,len(data),digest(data),name in changes])
    if name.startswith('tools/ui-check/catalog/') and name.endswith('.json'):
        obj = json.loads(text)
        for action in obj['actions']:
            catalog.append(action)
        cases += obj['scenarios']
    if '/vendor/' in name or name.startswith('frontend/icons/'):
        continue
    lines = text.splitlines()
    for i, line in enumerate(lines,1):
        ref = f'{name}:{i}'
        if name.startswith('frontend/') and name.endswith(('.css','.js')):
            for m in re.finditer(r'@keyframes\s+([\w-]+)|(?:^|[;{\s])(animation|transition)\s*:\s*([^;}]+)|\.(animate)\s*\(|\b(requestAnimationFrame|setInterval)\s*\(',line):
                kind = 'keyframes' if m[1] else (m[2] or m[4] or m[5])
                motion.append([kind, m[1] or m[3] or line.strip()[:170],ref])
            if name.endswith('.js'):
                matches = re.findall(r"""['"]((?:(?:Ctrl|Alt|Cmd|Shift|Meta|Control|⌘)[+ ]|F\d{1,2}\b)[^'"\n]{0,62})['"]""",line)
                matches.extend(re.findall(r"""\b(?:key|code)\s*={2,3}\s*['"]([^'"]+)['"]""",line))
                for key in dict.fromkeys(matches):
                    commands.append([key.strip(),ref])
                if re.search(r'\blocalStorage\.(?:getItem|setItem|removeItem)',line):
                    entries.append([line.strip()[:155],ref])
        if name.endswith('.go'):
            if name.startswith('internal/client/') and not name.endswith('_test.go'):
                m = re.match(r'^func \(\w+ \*App\) ([A-Z]\w*)\(',line)
                if m: methods.append([m[1],ref])
            m = re.match(r'^func ((?:Test|Benchmark|Fuzz)[A-Z]\w*)\(',line)
            if m and name.endswith('_test.go'): tests.append(['Go',m[1],ref])
        if name.endswith('.mjs') and name.startswith(('tools/ui-check/','tests/')):
            m = re.search(r"""(?:^|\s)(?:it|test)(?:\.(?:skip|only))?\s*\(\s*(['"\x60])(.+?)\1\s*,""",line)
            if m: tests.append(['JS',m[2],ref])
ids = {a["id"] for a in catalog}
assert len(ids)==len(catalog)
assert not {x for c in cases for x in c["actions"] if x not in ids}
assert len(set(c["id"] for c in cases))==len(cases)
actions = {a["id"]:a for a in catalog}
for a in catalog:
    assert (BASE / a['source'].split(':')[0]).is_file(),a['source']
save("A-actions.md", table("Действия в эталонном клиенте", f"{len(ids)} записей. Формулировки и точки входа дословно из tools/ui-check/catalog. Совпадение ID связывает действие со сценарием в B. Это исходный чек-лист, статус переноса ведётся отдельно.", ["ID","Команда","Как вызвать","Источник"],[[a[k] for k in ('id','label','entry','source')] for a in catalog]))
sections = []
for case in cases:
    sections.extend(["## "+case["id"], '', ', '.join(case['actions'])+' · '+case.get('risk','—'),''])
    for j,step in enumerate(case['steps'],1):
        sections.append(f"{j}. {step}")
    sections.extend(['','**Ожидается**  '+case['expected'],''])
save("B-scenarios.md",numbered("Приёмочные цепочки", f"{len(cases)} сценариев из прежнего каталога. Сохраняются исходные шаги и ожидаемые результаты. Наличие сценария не означает его прохождение.", sections))
save("C-motion.md",table("Анимации и источники кадров", "Механический указатель к визуальной ревизии. requestAnimationFrame включает разовые измерения DOM, setInterval включает служебные таймеры. Для переходов приведена декларация, для JS — строка вызова.",["Тип","Имя или операция","Строка"],motion))
save("D-keys.md",table("Сочетания и проверки клавиш", "Раздел D дополняет описания управления. Здесь и подписи, и низкоуровневые ветви, в том числе отменённые обработчиками. Проверяйте условия вокруг указанной строки.",["Клавиша или подсказка","Строка"],commands))
save("E-boundary.md",table("Граница клиента с Wails","Экспортированные методы *client.App. При переносе восстанавливаем контракт операции. Код UI не должен читать ключи самостоятельно.",["Метод","Определение"],sorted(methods))+'\n\n'+table("Настройки на устройстве","Указатель к обращениям localStorage в интерфейсе. Отдельно проверять резервные пути запуска без Go.",["Операция","Строка"],entries))
save("F-tests.md",table("Указатель к проверкам","Статические заголовки тестов, бенчмарков и fuzz-функций. Динамические наборы, подслучаи и прогоны разных ОС отдельно не подсчитаны.",["Стек","Тест","Источник"],tests))
groups = collections.defaultdict(list)
def history(rev,path,data):
    if len(data)>2000000:raise ValueError(path)
    text = data.decode("utf-8-sig").replace('\r\n','\n')
    groups[rev].append([path, digest(text.encode()), len(text.splitlines()), [s.strip('# ') for s in text.splitlines() if s.startswith('## ')]])
for file in sorted((BASE/'output/source-archives').glob('Videron-*-source.zip')):
    with zipfile.ZipFile(file) as z:
        for i in z.infolist():
            if i.filename.endswith('.md') and i.file_size<2000000 and (i.filename.count('/')==1 or '/docs/' in i.filename):
                history(file.stem,i.filename.split('/',1)[1],z.read(i))
for tag in git('tag','--list','--sort=version:refname','v[0-9]*').splitlines():
    for path in git('ls-tree','-r','--name-only',tag,'--','README.md','README.ru.md','docs').splitlines():
        if path.endswith('.md'):
            history(tag,path,git('show',tag+':'+path).encode())
rows,seen=[],{}
for rev,docs in groups.items():
    for path,sha,count,headers in docs:
        prev = seen.setdefault(sha,rev)
        rows.append([rev,path,count,sha[:12],"как "+prev if prev!=rev else " · ".join(headers) or '—'])
save("G-archives.md",table("Проверенные источники прошлых версий","README и документация в локальных ZIP и тегах Git. Повторы определены по SHA-256 текста после нормализации CRLF и BOM, показаны первые 12 знаков. Подробные выводы в исторической сверке.",["Срез","Документ","Строк","SHA-256","Разделы или совпадение"],rows))
counts = dict(actions=len(ids), scenarios=len(cases), unused=sorted(ids-set(x for c in cases for x in c['actions'])), methods=len(methods), keyboard=len(commands), motion=dict(collections.Counter(m[0] for m in motion)), tests=dict(collections.Counter(t[0] for t in tests)),files=len(evidence), local=sum(e[-1] for e in evidence), archives=len(rows), unique_docs=len(seen))
save("baseline.json", json.dumps(dict(commit=head, counts=counts, columns=['path','bytes','sha256','local_edits'], files=evidence, documents=groups),ensure_ascii=False,indent=2))
print(json.dumps(counts,ensure_ascii=False))
