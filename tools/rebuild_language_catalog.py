"""Rebuild Videron's English language pack template (Python 3, no dependencies).

language-map.json is the editable catalog of native Russian UI text and English
pack keys. Use matching {named} placeholders in both languages. Running this
script without arguments retains all existing pack keys, including those from
the Go app. To refresh the upstream baseline, pass --frontend PATH pointing
to that app's frontend directory. --check validates without writing and flags
unmapped Russian literals and incorrect arguments in literal UI calls.
When editing an English key, keep its previous spelling in language-aliases.json
so installed packs can still translate the corresponding Russian label.

    python -X utf8 tools/rebuild_language_catalog.py
    python -X utf8 tools/rebuild_language_catalog.py --check
    python -X utf8 tools/rebuild_language_catalog.py --frontend ../Videron/frontend
"""
import argparse
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "assets"
CATALOG = ASSETS / "language-map.json"
ALIASES = ASSETS / "language-aliases.json"
TEMPLATE = ASSETS / "language-template.json"
TOKEN = re.compile(r"\{([a-zA-Z_][a-zA-Z_0-9]*)\}")
POSITIONAL = re.compile(r"\{[0-9]*(?::[^{}]*)?\}")
UI_CALL = re.compile(r'\btr(?:_owned|_format)?\(\s*("(?:[^"\\]|\\.)*")')
# Check literal keys and tuple arrays only. Allow indexing inside an argument.
FORMAT_CALL = re.compile(
    r'\btr_format\(\s*("(?:[^"\\]|\\.)*")\s*,\s*&\[((?:[^\[\]]|\[[^\[\]]*\])*)\]\s*,?\s*\)'
)
FORMAT_PARAM = re.compile(r'\(\s*"([a-zA-Z_][a-zA-Z_0-9]*)"\s*,')
PLAIN_CALL = re.compile(r'\btr(?:_owned)?\(\s*("(?:[^"\\]|\\.)*")')


CYRILLIC = re.compile("[А-Яа-яЁё]")
STRING = re.compile(r'"((?:\\.|[^"\\])*)"')
TEST_MODULE = re.compile(r"(?ms)^#\[cfg\(test\)\]\s*mod \w+\s*\{.*?^}")
# Fixtures, device detection and the parser's non-UI Display implementation.
# Keep these exceptions file-specific so a new label elsewhere still fails.
NON_UI = {
    "lib.rs": {"Запись {}", "Строка {}   ·   Столбец {}"},
    "library_search/map/bench.rs": {"маяк"},
    "library_search/map/bench/tasks.rs": {"Проверить маршрут", "Сверить координаты", "Обновить схему", "Выбрать точку"},
    "editor_reading.rs": {"За"},
    # mcp_idea and mcp_tasks map both internal errors to STALE in mcp.rs.
    "storage/mcp.rs": {"Не удалось подготовить заметку для агента", "У задач этой заметки повторяются ключи"},
    "voice_ui.rs": {"Студийный микрофон USB"},
    "voice/native.rs": {"стерео микшер", "стереомикшер"},
    "voice/speech.rs": {"Студийный микрофон USB", "Утром встретиться у", "Утром встретиться у маяка"},
    "delimited/parser.rs": {"{} в записи {} (байт {})"},
}


def unique_entries(items):
    result = {}
    for key, value in items:
        if key in result:
            raise ValueError(f"Duplicate language key: {key!r}")
        result[key] = value
    return result


def read(path):
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_entries)


def check_text(text):
    if not isinstance(text, str) or not text.strip() or "\0" in text:
        raise ValueError(f"Missing or invalid text: {text!r}")
    if len(text.encode("utf-16-le")) > 2 * 4096:
        raise ValueError(f"Language key too long: {text[:64]!r}")


def build_template(catalog, baseline):
    if baseline.get("apiVersion") != 1 or baseline.get("type") != "language":
        raise ValueError("Expected a Videron v1 language template")
    if not isinstance(baseline.get("messages"), dict) or not baseline["messages"]:
        raise ValueError("Expected a nonempty language dictionary")
    if not isinstance(catalog, dict) or not catalog:
        raise ValueError("Expected a nonempty Russian-to-English catalog")
    for russian, english in catalog.items():
        check_text(russian)
        check_text(english)
        if sorted(TOKEN.findall(russian)) != sorted(TOKEN.findall(english)):
            raise ValueError(f"Placeholder mismatch: {russian!r} / {english!r}")
        if POSITIONAL.search(russian) or POSITIONAL.search(english):
            raise ValueError(f"Use named placeholders: {russian!r}")
    keys = set(baseline["messages"]).union(catalog.values())
    for key in keys:
        check_text(key)
        if CYRILLIC.search(key):
            raise ValueError(f"Cyrillic in English key: {key!r}")
    # Each key occurs twice in the English template, once as the value.
    # UTF-16 bytes per key therefore equal the pair's combined code-unit count.
    units = sum(len(key.encode("utf-16-le")) for key in keys)
    if len(keys) > 8192 or units > 2 * 1024 * 1024:
        raise ValueError("Template exceeds language pack limits")
    return {**baseline, "messages": {k: k for k in sorted(keys)}}


def check_aliases(catalog, aliases, template):
    for russian, previous in aliases.items():
        check_text(previous)
        if russian not in catalog or previous == catalog[russian]:
            raise ValueError(f"Unknown or redundant language alias: {russian!r}")
        if previous not in template["messages"]:
            raise ValueError(f"Missing legacy English key: {previous!r}")
        if sorted(TOKEN.findall(russian)) != sorted(TOKEN.findall(previous)):
            raise ValueError(f"Placeholder mismatch: {russian!r} / {previous!r}")


def format_errors(source):
    for match in FORMAT_CALL.finditer(source):
        required = sorted(set(TOKEN.findall(match[1])))
        supplied = sorted(FORMAT_PARAM.findall(match[2]))
        if required != supplied:
            yield match.start(), f"{match[1]} expects {required}, got {supplied}"
    for match in PLAIN_CALL.finditer(source):
        if TOKEN.search(match[1]):
            yield match.start(), f"Use tr_format to interpolate {match[1]}"


def check_ui_calls(catalog):
    missing = set()
    for path in sorted((ROOT / "src").rglob("*.rs")):
        source = path.read_text(encoding="utf-8")
        for offset, issue in format_errors(source):
            line = source.count("\n", 0, offset) + 1
            missing.add(f"{path.relative_to(ROOT)}:{line}: {issue}")
        for match in UI_CALL.finditer(source):
            literal = match.group(1)
            if not CYRILLIC.search(literal):
                continue
            key = json.loads(literal)
            if key not in catalog:
                line = source.count("\n", 0, match.start()) + 1
                missing.add(f"{path.relative_to(ROOT)}:{line}: {literal}")
        if "checks" in path.name or "test" in path.name or "tests" in path.parts:
            continue
        exceptions = NON_UI.get(path.relative_to(ROOT / "src").as_posix(), ())
        source = TEST_MODULE.sub(lambda m: "\n" * m.group().count("\n"), source)
        for number, line in enumerate(source.splitlines(), 1):
            if line.lstrip().startswith("//") or not CYRILLIC.search(line):
                continue
            for raw in STRING.findall(line):
                # Single letters also occur as keyboard layout aliases.
                if len(raw) < 2 or not CYRILLIC.search(raw):
                    continue
                try:
                    key = json.loads(f'"{raw}"')
                except json.JSONDecodeError:
                    key = raw
                if key not in catalog and key not in exceptions:
                    missing.add(f'{path.relative_to(ROOT)}:{number}: "{raw}"')
        for match in re.finditer(r'\.child\(\s*"[^"\n]*[А-Яа-яЁё][^"\n]*"', source):
            line = source.count("\n", 0, match.start()) + 1
            missing.add(f"{path.relative_to(ROOT)}:{line}: untranslated {match.group()}")
    if missing:
        raise SystemExit("Unlocalized UI strings:\n" + "\n".join(sorted(missing)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--frontend", type=Path, help="Go frontend directory")
    parser.add_argument("--check", action="store_true", help="validate without writing")
    args = parser.parse_args()
    source = args.frontend / "languages/template.json" if args.frontend else TEMPLATE
    catalog = read(CATALOG)
    baseline = read(source)
    if args.frontend and TEMPLATE.exists():
        # A refresh must also preserve older Rust keys used in installed packs.
        baseline["messages"].update(read(TEMPLATE)["messages"])
    template = build_template(catalog, baseline)
    aliases = dict(sorted(read(ALIASES).items()))
    check_aliases(catalog, aliases, template)
    catalog = dict(sorted(catalog.items()))
    if args.check:
        check_ui_calls(catalog)
    for path, data in [(CATALOG, catalog), (ALIASES, aliases), (TEMPLATE, template)]:
        contents = json.dumps(data, ensure_ascii=False, indent=2) + "\n"
        if args.check:
            if contents != path.read_text(encoding="utf-8"):
                raise SystemExit(f"{path.name} is out of date. Run {Path(__file__).name}.")
        else:
            path.write_bytes(contents.encode("utf-8"))
    print(f"{len(catalog)} Russian messages, {len(template['messages'])} English keys")


if __name__ == "__main__":
    main()
