//! Read-only projection of the sparse, A1-addressed tables used by the desktop
//! client. The calculator only sees supplied sheet data. It never runs scripts.
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

const ROWS: usize = 500;
const COLS: usize = 52;
const MAX_INPUT: usize = 32_768;
const MAX_DEPTH: usize = 64;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Computed numeric value before localization or rounding for display.
    pub number: Option<f64>,
    pub text: String,
    pub right: bool,
    pub header: bool,
    pub error: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub rows: usize,
    pub cols: usize,
    pub show_name: bool,
    pub show_row_numbers: bool,
    pub show_column_letters: bool,
    pub(crate) header_rows: Vec<usize>,
    pub(crate) header_cols: Vec<usize>,
    cells: HashMap<usize, Cell>,
}

impl Table {
    fn header(&self, row: usize, col: usize) -> bool {
        self.header_rows.binary_search(&row).is_ok() || self.header_cols.binary_search(&col).is_ok()
    }
    /// Indices start at zero. Empty header cells still have a background.
    pub fn cell(&self, row: usize, col: usize) -> &Cell {
        static EMPTY: Cell = Cell {
            number: None,
            text: String::new(),
            right: false,
            header: false,
            error: false,
        };
        static HEADER: Cell = Cell {
            number: None,
            text: String::new(),
            right: false,
            header: true,
            error: false,
        };
        if row >= self.rows || col >= self.cols {
            return &EMPTY;
        }
        self.cells.get(&(row * COLS + col)).unwrap_or_else(|| {
            if self.header(row, col) {
                &HEADER
            } else {
                &EMPTY
            }
        })
    }

    fn normalize(raw: &Value) -> Option<Self> {
        if raw["type"] != "table"
            || ["sealed", "vault", "password"]
                .iter()
                .any(|k| raw.get(*k).is_some())
        {
            return None;
        }
        let name = raw["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Table");
        let dim = |key: &str, fallback: f64, upper: usize| {
            raw[key]
                .as_f64()
                .unwrap_or(fallback)
                .clamp(1., upper as f64)
        };
        let rows = dim("rows", 5., ROWS) as usize;
        let cols = dim("cols", 4., COLS) as usize;
        let headers = |key: &str, len: usize| {
            let mut out: Vec<_> = raw[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .filter(|&v| v.fract() == 0. && v >= 0. && v < len as f64)
                .map(|v| v as usize)
                .collect();
            out.sort_unstable();
            out.dedup();
            out
        };
        Some(Self {
            name: name.chars().take(80).collect(),
            width: dim("w", 450., 65536) as f32,
            height: dim("h", 205., 65536) as f32,
            rows,
            cols,
            show_name: raw["showName"] != false,
            show_row_numbers: raw["showRowNumbers"] != false,
            show_column_letters: raw["showColumnLetters"] != false,
            header_rows: headers("headerRows", rows),
            header_cols: headers("headerCols", cols),
            cells: HashMap::new(),
        })
    }
}

/// Zero-based labels A through AZ, just like table-engine.js.
pub fn column(col: usize) -> String {
    if col >= COLS {
        return String::new();
    }
    let ch = char::from(b'A' + (col % 26) as u8);
    if col < 26 {
        ch.to_string()
    } else {
        format!("A{ch}")
    }
}

fn address(text: &str, table: &Table) -> Option<usize> {
    let (row, col) = coordinates(text)?;
    (row < table.rows && col < table.cols).then_some(row * COLS + col)
}

/// Shared A1 syntax for the formula evaluator, canvas edits and chart ranges.
pub fn coordinates(text: &str) -> Option<(usize, usize)> {
    let text = text.strip_prefix('$').unwrap_or(text);
    let mut col = 0;
    let mut i = 0;
    for b in text.bytes().take_while(u8::is_ascii_alphabetic) {
        i += 1;
        if i > 2 {
            return None;
        }
        col = col * 26 + usize::from(b.to_ascii_uppercase() - b'A' + 1);
    }
    let digits = text[i..].strip_prefix('$').unwrap_or(&text[i..]);
    if col == 0
        || col > COLS
        || digits.len() > 3
        || !matches!(digits.as_bytes().first(), Some(b'1'..=b'9'))
    {
        return None;
    }
    let row = digits.parse::<usize>().ok()?;
    (row <= ROWS).then_some((row - 1, col - 1))
}

pub fn parse(raw: &Value) -> Option<Table> {
    parse_all(std::slice::from_ref(raw)).pop().flatten()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    sheet: usize,
    index: usize,
}

#[derive(Clone, Copy)]
struct Range {
    first: Key,
    last: Key,
}

impl Range {
    fn indices(&self) -> impl Iterator<Item = Key> {
        let (a, b) = (self.first.index, self.last.index);
        let (x, y) = (a % COLS, b % COLS);
        let sheet = self.first.sheet;
        (a.min(b) / COLS..=a.max(b) / COLS).flat_map(move |row| {
            (x.min(y)..=x.max(y)).map(move |col| Key {
                sheet,
                index: row * COLS + col,
            })
        })
    }
}

#[derive(Clone)]
enum Atom {
    Number(f64),
    Text(Arc<str>),
    Fault(&'static str),
    Range(Range),
    Blank,
    Unsupported,
}

type Result<T> = std::result::Result<T, &'static str>;
// An unsupported expression stays visible in its original form. Its dependents
// must not treat a missing value as a number, even inside SUM or COUNT.
const UNSUPPORTED: &str = "";
const SYNTAX: &str = "#ERROR!";
const INVALID: &str = "#VALUE!";
const REF: &str = "#REF!";
const NUM: &str = "#NUM!";
const DIV0: &str = "#DIV/0!";
const CYCLE: &str = "#CYCLE!";
const ERRORS: [&str; 7] = [SYNTAX, INVALID, REF, NUM, DIV0, CYCLE, "#NAME?"];

fn finite(value: f64) -> Result<f64> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(NUM)
    }
}

impl Atom {
    fn number(value: f64) -> Self {
        match finite(value) {
            Ok(n) => Self::Number(n),
            Err(err) => Self::Fault(err),
        }
    }
    fn scalar(&self) -> Result<f64> {
        match self {
            Self::Number(n) => Ok(*n),
            Self::Blank => Ok(0.),
            Self::Text(s) if s.is_empty() => Ok(0.),
            Self::Fault(e) => Err(e),
            Self::Unsupported => Err(UNSUPPORTED),
            _ => Err(INVALID),
        }
    }
}

/// Russian Intl.NumberFormat, twelve significant digits, grouped thousands.
pub fn number_text(n: f64) -> String {
    if n == 0. {
        return "0".into();
    }
    // Up to twelve integer digits need no rounding or exponent conversion.
    // Group from the right so inserting a separator never shifts the next index.
    if n.abs() < 1e12 && n.fract() == 0. {
        let mut text = (n as i64).to_string();
        let sign_len = usize::from(n < 0.);
        let mut end = text.len();
        while end > sign_len + 3 {
            end -= 3;
            text.insert(end, '\u{a0}');
        }
        return text;
    }
    significant_digits(n)
}

fn significant_digits(n: f64) -> String {
    let sign = if n < 0. { "-" } else { "" };
    let n = n.abs();
    // Intl rounds decimal ties away from zero. Formatting a binary float
    // directly to a fixed precision would use ties-to-even instead.
    let sci = format!("{n:e}");
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((&sci, "0"));
    let mut exp = exponent.parse::<i32>().unwrap_or(0);
    let mut digits = mantissa.replace('.', "");
    if digits.len() > 12 {
        let bump = u64::from(digits.as_bytes()[12] >= b'5');
        let rounded = digits[..12].parse::<u64>().unwrap_or(0) + bump;
        digits = rounded.to_string();
        if digits.len() > 12 {
            exp += 1;
            digits.truncate(1);
        }
    }
    if !(1e-7..1e15).contains(&n) {
        let mut mantissa = digits.trim_end_matches('0').to_owned();
        if mantissa.len() > 1 {
            mantissa.insert(1, ',')
        }
        return format!("{sign}{mantissa}E{exp}");
    }
    let split = (exp + 1).max(0) as usize;
    let mut out = sign.to_string();
    for i in 0..split {
        if i != 0 && (split - i) % 3 == 0 {
            out.push('\u{a0}')
        }
        out.push(char::from(
            digits.as_bytes().get(i).copied().unwrap_or(b'0'),
        ));
    }
    if split == 0 {
        out.push('0')
    }
    if let Some(tail) = digits.get(split..) {
        let tail = tail.trim_end_matches('0');
        if !tail.is_empty() {
            out.push(',');
            out.extend(std::iter::repeat_n('0', (-exp - 1).max(0) as usize));
            out.push_str(tail);
        }
    }
    out
}

fn input(raw: &str) -> Atom {
    if let Some(quoted) = raw.strip_prefix('\'') {
        return Atom::Text(quoted.into());
    }
    // Ordinary numeric cells can be parsed directly from the workbook.
    let trimmed = raw.trim();
    let mut text = if trimmed.contains(',') {
        Cow::Owned(trimmed.replace(',', "."))
    } else {
        Cow::Borrowed(trimmed)
    };
    if text.contains([' ', '\u{a0}', '\u{202f}']) {
        let unsigned = text.strip_prefix(['+', '-']).unwrap_or(&text);
        let (whole, dec) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
        let mut groups = whole.split([' ', '\u{a0}', '\u{202f}']);
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        if !digits(dec)
            || !groups.next().is_some_and(|s| s.len() <= 3 && digits(s))
            || !groups.all(|s| s.len() == 3 && digits(s))
        {
            return Atom::Text(raw.into());
        }
        text.to_mut().retain(|c| !c.is_whitespace());
    }
    if text
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'))
        && let Ok(n) = text.parse::<f64>()
    {
        return Atom::number(n);
    }
    Atom::Text(raw.into())
}

enum Op {
    Push(Atom),
    Read(Key),
    Unary(u8),
    Binary(u8),
    Call(Function, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Function {
    Sum,
    Average,
    Count,
    Min,
    Max,
    Abs,
    Round,
}

impl Function {
    fn lookup(name: &str) -> Option<Self> {
        Some(match name.to_uppercase().as_str() {
            "SUM" | "СУММ" => Self::Sum,
            "AVERAGE" | "СРЗНАЧ" => Self::Average,
            "MIN" | "МИН" => Self::Min,
            "MAX" | "МАКС" => Self::Max,
            "COUNT" | "СЧЁТ" | "СЧЕТ" => Self::Count,
            "ABS" => Self::Abs,
            "ROUND" | "ОКРУГЛ" => Self::Round,
            _ => return None,
        })
    }
}

// A note may have multiple drawing blocks with the same table names and IDs.
// Local tables win. A cross-block name must be unique within the whole note.
type Names = HashMap<String, Option<usize>>;

fn register(names: &mut Names, name: &str, sheet: usize) {
    names
        .entry(name.to_lowercase())
        .and_modify(|v| *v = None)
        .or_insert(Some(sheet));
}

fn has_semicolon(text: &str) -> bool {
    let mut quote = None;
    for b in text.bytes() {
        match (quote, b) {
            (None, b';') => return true,
            (None, b'\'' | b'"') => quote = Some(b),
            (Some(q), c) if q == c => quote = None,
            _ => {}
        }
    }
    false
}

struct Parser<'a> {
    rest: &'a str,
    semicolons: bool,
    code: Vec<Op>,
    origin: usize,
    tables: &'a [Option<Table>],
    local: &'a Names,
    unique: &'a Names,
}

impl Parser<'_> {
    fn eat(&mut self, token: &str) -> bool {
        self.rest = self.rest.trim_start();
        if let Some(tail) = self.rest.strip_prefix(token) {
            self.rest = tail;
            true
        } else {
            false
        }
    }

    fn quote(&mut self, delimiter: char) -> Result<String> {
        let mut out = String::new();
        loop {
            let (part, tail) = self.rest.split_once(delimiter).ok_or(SYNTAX)?;
            out.push_str(part);
            self.rest = tail;
            if !self.rest.starts_with(delimiter) {
                return Ok(out);
            }
            out.push(delimiter);
            self.rest = &self.rest[1..];
        }
    }

    fn number(&mut self, decimal_comma: bool) -> Result<()> {
        let start = self.rest;
        self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if self.rest.starts_with('.')
            || (decimal_comma
                && self.rest.starts_with(',')
                && self.rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
        {
            self.rest = self.rest[1..].trim_start_matches(|c: char| c.is_ascii_digit());
        }
        if self.rest.starts_with(['e', 'E']) {
            self.rest = &self.rest[1..];
            self.rest = self
                .rest
                .strip_prefix(['+', '-'])
                .unwrap_or(self.rest)
                .trim_start_matches(|c: char| c.is_ascii_digit());
        }
        let raw = &start[..start.len() - self.rest.len()];
        let number = raw.replace(',', ".").parse::<f64>().map_err(|_| SYNTAX)?;
        self.code.push(Op::Push(Atom::number(number)));
        Ok(())
    }

    fn reference(&mut self, default_sheet: usize) -> Result<Key> {
        self.rest = self.rest.trim_start();
        let name = if self.eat("'") {
            Some(self.quote('\'')?)
        } else {
            let rest = self.rest.trim_start_matches(|c: char| {
                c.is_alphanumeric() || matches!(c, '_' | '.' | ' ' | '\t')
            });
            if rest.starts_with("::") || rest.starts_with('!') {
                let name = self.rest[..self.rest.len() - rest.len()]
                    .trim_end()
                    .to_owned();
                self.rest = rest;
                Some(name)
            } else {
                None
            }
        };
        let sheet = if let Some(name) = name {
            if !self.eat("::") && !self.eat("!") {
                return Err(SYNTAX);
            }
            self.rest = self.rest.trim_start();
            let name = name.to_lowercase();
            self.local
                .get(&name)
                .or_else(|| self.unique.get(&name))
                .copied()
                .flatten()
                .ok_or(UNSUPPORTED)?
        } else {
            default_sheet
        };
        let raw = self.rest;
        self.rest = self
            .rest
            .trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '$');
        let addr = &raw[..raw.len() - self.rest.len()];
        if !addr.ends_with(|c: char| c.is_ascii_digit()) {
            return Err(UNSUPPORTED);
        }
        let index = address(addr, self.tables[sheet].as_ref().ok_or(REF)?).ok_or(REF)?;
        Ok(Key { sheet, index })
    }

    fn identifier(&mut self, depth: usize) -> Result<()> {
        let rest = self.rest.trim_start_matches(|c: char| c.is_alphabetic());
        if let Some(tail) = rest.trim_start().strip_prefix('(') {
            let name = &self.rest[..self.rest.len() - rest.len()];
            let function = Function::lookup(name).ok_or(UNSUPPORTED)?;
            self.rest = tail;
            let mut argc = 0;
            if !self.eat(")") {
                loop {
                    self.expr(0, depth + 1, self.semicolons || function == Function::Abs)?;
                    argc += 1;
                    if self.eat(")") {
                        break;
                    }
                    if !self.eat(",") && !self.eat(";") {
                        return Err(SYNTAX);
                    }
                }
            }
            self.code.push(Op::Call(function, argc));
        } else {
            let first = self.reference(self.origin)?;
            if self.eat(":") {
                if self.rest.trim_start().starts_with('#') {
                    return Err(REF);
                }
                let last = self.reference(first.sheet)?;
                if first.sheet != last.sheet {
                    return Err(REF);
                }
                self.code.push(Op::Push(Atom::Range(Range { first, last })));
            } else {
                self.code.push(Op::Read(first));
            }
        }
        Ok(())
    }

    // Only the syntax tree recurses, with a hard nesting bound. Dependencies
    // between cells use heap frames rather than the thread stack.
    fn expr(&mut self, min: u8, depth: usize, decimal_comma: bool) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(NUM);
        }
        self.rest = self.rest.trim_start();
        let first = *self.rest.as_bytes().first().ok_or(SYNTAX)?;
        match first {
            b'+' | b'-' => {
                self.rest = &self.rest[1..];
                self.expr(3, depth + 1, decimal_comma)?;
                self.code.push(Op::Unary(first));
            }
            b'(' => {
                self.rest = &self.rest[1..];
                self.expr(0, depth + 1, true)?;
                if !self.eat(")") {
                    return Err(SYNTAX);
                }
            }
            b'"' => {
                self.rest = &self.rest[1..];
                let text = self.quote('"')?;
                self.code.push(Op::Push(Atom::Text(text.into())));
            }
            b'0'..=b'9' | b'.' | b',' => self.number(decimal_comma)?,
            b'#' => {
                let err = ERRORS
                    .into_iter()
                    .find(|e| {
                        self.rest
                            .get(..e.len())
                            .is_some_and(|s| s.eq_ignore_ascii_case(e))
                    })
                    .ok_or(SYNTAX)?;
                return Err(err);
            }
            _ => self.identifier(depth)?,
        }
        loop {
            self.rest = self.rest.trim_start();
            let Some(&op) = self.rest.as_bytes().first() else {
                break;
            };
            let precedence = match op {
                b'%' => {
                    self.code.push(Op::Unary(op));
                    self.rest = &self.rest[1..];
                    continue;
                }
                b'+' | b'-' => 1,
                b'*' | b'/' => 2,
                b'^' => 4,
                _ => break,
            };
            if precedence < min {
                break;
            }
            self.rest = &self.rest[1..];
            self.expr(precedence + u8::from(op != b'^'), depth + 1, decimal_comma)?;
            self.code.push(Op::Binary(op));
        }
        Ok(())
    }
}

fn scaled(n: f64, shift: i32) -> f64 {
    let sci = format!("{n:e}");
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((&sci, "0"));
    let e = exponent.parse::<i32>().unwrap_or(0) + shift;
    format!("{mantissa}e{e}").parse().unwrap_or(f64::INFINITY)
}

fn round(n: f64, places: f64) -> f64 {
    let d = places as i32;
    if n == 0. || d > 308 {
        return n;
    }
    if d < -308 {
        return 0.;
    }
    let expanded = scaled(n, d);
    if !expanded.is_finite() {
        return n;
    }
    scaled(expanded.round(), -d)
}

type Cache = HashMap<Key, Atom>;

fn aggregate(f: Function, args: &[Atom], cache: &Cache) -> Result<f64> {
    use Function::*;
    match (f, args) {
        (Abs, [n]) => return Ok(n.scalar()?.abs()),
        (Round, [n]) => return Ok(round(n.scalar()?, 0.)),
        (Round, [n, d]) => return finite(round(n.scalar()?, d.scalar()?)),
        (Abs | Round, _) => return Err(INVALID),
        _ => {}
    }
    let mut count = 0u32;
    let mut sum = 0.;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut include = |n: &Atom| {
        match n {
            Atom::Number(n) => {
                count += 1;
                sum += n;
                min = min.min(*n);
                max = max.max(*n);
            }
            Atom::Fault(e) if f != Count || *e == CYCLE => return Err(*e),
            Atom::Unsupported => return Err(UNSUPPORTED),
            _ => {}
        }
        Ok(())
    };
    for arg in args {
        if let Atom::Range(r) = arg {
            for k in r.indices() {
                if let Some(value) = cache.get(&k) {
                    include(value)?
                }
            }
        } else {
            include(arg)?
        }
    }
    match f {
        Sum => finite(sum),
        Count => Ok(f64::from(count)),
        Average if count == 0 => Err(DIV0),
        Average => finite(sum / f64::from(count)),
        Min if count > 0 => Ok(min),
        Max if count > 0 => Ok(max),
        _ => Ok(0.),
    }
}

fn evaluate(code: Vec<Op>, cache: &Cache) -> Result<Atom> {
    let mut stack = Vec::<Atom>::new();
    for op in code {
        let v = match op {
            Op::Push(a) => a,
            Op::Read(key) => cache.get(&key).cloned().unwrap_or(Atom::Blank),
            Op::Unary(op) => {
                let v = stack.pop().ok_or(SYNTAX)?.scalar()?;
                Atom::Number(match op {
                    b'-' => -v,
                    b'%' => v / 100.,
                    _ => v,
                })
            }
            Op::Binary(op) => {
                let right = stack.pop().ok_or(SYNTAX)?;
                let a = stack.pop().ok_or(SYNTAX)?.scalar()?;
                let b = right.scalar()?;
                Atom::Number(finite(match op {
                    b'+' => a + b,
                    b'-' => a - b,
                    b'*' => a * b,
                    b'/' if b == 0. => return Err(DIV0),
                    b'/' => a / b,
                    b'^' => a.powf(b),
                    _ => return Err(SYNTAX),
                })?)
            }
            Op::Call(function, n) => {
                let start = stack.len().checked_sub(n).ok_or(SYNTAX)?;
                let result = aggregate(function, &stack[start..], cache)?;
                stack.truncate(start);
                Atom::Number(result)
            }
        };
        stack.push(v);
    }
    match stack.pop() {
        Some(Atom::Range(_)) => Err(INVALID),
        Some(result) => Ok(result),
        None => Err(SYNTAX),
    }
}

enum Task {
    Visit(Key),
    Finish(Key, Vec<Op>),
}

fn schedule(
    parser: &mut Parser<'_>,
    budget: &mut usize,
    tasks: &mut Vec<Task>,
    key: Key,
) -> Result<()> {
    if parser.rest.len() >= MAX_INPUT {
        return Err(NUM);
    }
    *budget = budget
        .checked_sub(parser.rest.len() + 1)
        .ok_or(UNSUPPORTED)?;
    parser.expr(0, 0, true)?;
    if !parser.rest.is_empty() {
        return Err(SYNTAX);
    }
    // Count expanded ranges before scheduling them. A short malicious formula
    // can otherwise request millions of lookups in a sparse, nearly empty file.
    let mut needed = 0;
    for op in &parser.code {
        match op {
            Op::Read(_) => needed += 1,
            Op::Push(Atom::Range(r)) => {
                let (a, b) = (r.first.index, r.last.index);
                needed += ((a / COLS).abs_diff(b / COLS) + 1) * ((a % COLS).abs_diff(b % COLS) + 1);
            }
            _ => {}
        }
    }
    *budget = budget.checked_sub(needed).ok_or(UNSUPPORTED)?;
    let start = tasks.len();
    for op in &parser.code {
        match op {
            Op::Read(k) => tasks.push(Task::Visit(*k)),
            Op::Push(Atom::Range(r)) => tasks.extend(r.indices().map(Task::Visit)),
            _ => {}
        }
    }
    tasks.insert(start, Task::Finish(key, std::mem::take(&mut parser.code)));
    Ok(())
}

fn fault(e: &'static str) -> Atom {
    if e == UNSUPPORTED {
        Atom::Unsupported
    } else {
        Atom::Fault(e)
    }
}

fn display(value: &Atom, raw: &str, budget: &mut usize) -> Cell {
    let mut cell = Cell::default();
    let text = match value {
        Atom::Number(n) => {
            cell.number = Some(*n);
            cell.text = number_text(*n);
            cell.right = true;
            return cell;
        }
        Atom::Text(s) => s.as_ref(),
        Atom::Fault(e) => *e,
        Atom::Unsupported => raw,
        _ => return cell,
    };
    // A reference to a long text must not amplify it across the whole grid.
    let limit = text.floor_char_boundary((*budget).min(MAX_INPUT).min(text.len()));
    *budget -= limit;
    cell.text.push_str(&text[..limit]);
    if limit < text.len() {
        cell.text.push('…')
    }
    cell.error = ERRORS.iter().any(|e| cell.text.starts_with(e));
    cell
}

/// Project one board in source order. Only unambiguous sheet names on this
/// board are resolved. Opaque/private elements are never added to the workbook.
pub fn parse_all(elements: &[Value]) -> Vec<Option<Table>> {
    parse_boards(&[elements]).pop().unwrap_or_default()
}

// Share the evaluator between full rendering and a single hypothetical cell.
// The latter only requests values reached by the formula dependency walk.
struct Workbook {
    tables: Vec<Option<Table>>,
    unique: Names,
    locals: Vec<Names>,
    board_index: Vec<usize>,
}
impl Workbook {
    fn new(boards: &[&[Value]]) -> Self {
        let mut unique = Names::new();
        let mut locals = vec![Names::new(); boards.len()];
        let mut board_index = Vec::new();
        let mut tables = Vec::new();
        let mut remaining = 120_000usize;
        for (board, elements) in boards.iter().enumerate() {
            for raw in *elements {
                board_index.push(board);
                let table = Table::normalize(raw).filter(|t| {
                    let Some(next) = remaining.checked_sub(t.rows * t.cols) else {
                        return false;
                    };
                    remaining = next;
                    true
                });
                if let Some(t) = &table {
                    register(&mut unique, &t.name, tables.len());
                    register(&mut locals[board], &t.name, tables.len());
                }
                tables.push(table);
            }
        }
        Self {
            tables,
            unique,
            locals,
            board_index,
        }
    }
    fn calculate<'a>(
        &self,
        roots: impl IntoIterator<Item = Key>,
        cache: &mut Cache,
        mut source: impl FnMut(Key) -> Option<Cow<'a, str>>,
        mut budget: usize,
    ) {
        let mut tasks = Vec::new();
        for key in roots {
            tasks.push(Task::Visit(key));
            while let Some(task) = tasks.pop() {
                match task {
                    Task::Visit(k) => {
                        if cache.contains_key(&k) {
                            continue;
                        }
                        let Some(raw) = source(k) else {
                            continue;
                        };
                        let Some(formula) = raw.strip_prefix('=') else {
                            if !raw.is_empty() {
                                cache.insert(k, input(&raw));
                            }
                            continue;
                        };
                        let mut parser = Parser {
                            rest: formula,
                            semicolons: has_semicolon(formula),
                            code: Vec::new(),
                            origin: k.sheet,
                            tables: &self.tables,
                            local: &self.locals[self.board_index[k.sheet]],
                            unique: &self.unique,
                        };
                        // A read while the frame is pending is a dependency cycle.
                        let state = match schedule(&mut parser, &mut budget, &mut tasks, k) {
                            Ok(()) => Atom::Fault(CYCLE),
                            Err(e) => fault(e),
                        };
                        cache.insert(k, state);
                    }
                    Task::Finish(k, code) => {
                        let result = evaluate(code, cache).unwrap_or_else(fault);
                        cache.insert(k, result);
                    }
                }
            }
        }
    }
}

/// Read an A1 value without scanning the sheet. Older files may use lowercase
/// column names or absolute markers on keys as well as on references.
pub fn stored_cell(table: &Value, row: usize, col: usize) -> Option<&Value> {
    if row >= ROWS || col >= COLS {
        return None;
    }
    let cells = table["cells"].as_object()?;
    if cells.is_empty() {
        return None;
    }
    let col_name = column(col);
    let mut key = format!("{}{}", col_name, row + 1);
    let visible = |v: &&Value| v.as_str().is_some_and(|s| !s.is_empty()) || v.is_number();
    if let Some(v) = cells.get(&key) {
        return Some(v).filter(visible);
    }
    // There are at most two letters and two optional dollar signs.
    let len = col_name.len();
    let mut letters = [0u8; 2];
    for mask in 0..(1 << len) {
        for (i, c) in col_name.bytes().enumerate() {
            letters[i] = if mask & (1 << i) == 0 {
                c
            } else {
                c.to_ascii_lowercase()
            };
        }
        for flags in 0..4 {
            if flags == 0 && mask == 0 {
                continue;
            }
            key.clear();
            if flags & 1 != 0 {
                key.push('$')
            }
            for &b in &letters[..len] {
                key.push(char::from(b))
            }
            if flags & 2 != 0 {
                key.push('$')
            }
            use std::fmt::Write;
            write!(key, "{}", row + 1).unwrap();
            if let Some(v) = cells.get(&key) {
                return Some(v).filter(visible);
            }
        }
    }
    None
}

/// Display one prospective cell without cloning the drawing, rewriting its
/// cells or evaluating unrelated formulas. All indices are zero-based. The
/// callback supplies pending values on the edited sheet, including clears.
pub fn preview_cell(
    elements: &[Value],
    sheet: usize,
    row: usize,
    col: usize,
    mut replacement: impl FnMut(usize, usize) -> Option<String>,
) -> Option<String> {
    if row >= ROWS || col >= COLS {
        return None;
    }
    let mut book = Workbook::new(&[elements]);
    // The projected cell can be in an appended row or column. Only the
    // local calculation's dimensions change until the pointer is released.
    let table = book.tables.get_mut(sheet)?.as_mut()?;
    table.rows = table.rows.max(row + 1);
    table.cols = table.cols.max(col + 1);
    let root = Key {
        sheet,
        index: row * COLS + col,
    };
    let mut cache = Cache::new();
    book.calculate(
        [root],
        &mut cache,
        |k| {
            let (r, c) = (k.index / COLS, k.index % COLS);
            if k.sheet == sheet
                && let Some(s) = replacement(r, c)
            {
                return Some(Cow::Owned(s));
            }
            let v = stored_cell(&elements[k.sheet], r, c)?;
            match v {
                Value::String(s) => Some(Cow::Borrowed(s)),
                Value::Number(n) => Some(Cow::Owned(n.to_string())),
                _ => None,
            }
        },
        100_000,
    );
    let mut budget = MAX_INPUT;
    match cache.get(&root) {
        Some(Atom::Unsupported) => None,
        Some(atom) => Some(display(atom, "", &mut budget).text),
        None => Some(String::new()),
    }
}

fn by_board(boards: &[&[Value]], tables: Vec<Option<Table>>) -> Vec<Vec<Option<Table>>> {
    let mut result = tables.into_iter();
    boards
        .iter()
        .map(|b| result.by_ref().take(b.len()).collect())
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Projection {
    Headers,
    Numbers,
    Display,
}

/// Each input slice contains the elements of one board. The returned arrays
/// preserve both indices and share a single note-wide calculation budget.
pub fn parse_boards(boards: &[&[Value]]) -> Vec<Vec<Option<Table>>> {
    project(boards, Projection::Display)
}

/// Every projection shares normalization and workbook limits. Chart-only
/// projections use the same evaluator but skip allocating display strings.
pub(crate) fn project(boards: &[&[Value]], mode: Projection) -> Vec<Vec<Option<Table>>> {
    let mut book = Workbook::new(boards);
    if mode == Projection::Headers {
        return by_board(boards, book.tables);
    }
    let elements = boards.iter().flat_map(|slice| slice.iter());
    // Bound the reservation by normalized dimensions, even for malformed
    // address maps. The workbook-wide cell limit already applies here.
    let mut capacity = 0;
    for (element, table) in elements.clone().zip(&mut book.tables) {
        if let Some(t) = table
            && let Some(raw) = element["cells"].as_object()
        {
            let count = raw.len().min(t.rows * t.cols);
            capacity += count;
            t.cells.reserve(count);
        }
    }
    let mut sources = HashMap::with_capacity(capacity);
    let mut order = Vec::with_capacity(capacity);
    let mut cache = Cache::with_capacity(capacity);
    for (sheet, (element, table)) in elements.zip(&book.tables).enumerate() {
        let Some(table) = table else { continue };
        let Some(raw) = element["cells"].as_object() else {
            continue;
        };
        for (addr, v) in raw {
            let Some(index) = address(addr, table) else {
                continue;
            };
            let key = Key { sheet, index };
            let text = match v {
                Value::String(s) if !s.is_empty() => s.as_str(),
                Value::Number(_) => "",
                _ => continue,
            };
            if sources.insert(key, text).is_none() {
                order.push(key);
            }
            if text.starts_with('=') {
                cache.remove(&key);
            } else {
                cache.insert(
                    key,
                    v.as_f64().map(Atom::number).unwrap_or_else(|| input(text)),
                );
            }
        }
    }
    book.calculate(
        order.iter().copied(),
        &mut cache,
        |k| sources.get(&k).copied().map(Cow::Borrowed),
        1_000_000,
    );
    let mut tables = book.tables;
    let mut output = MAX_OUTPUT;
    for key in order {
        if let Some(table) = &mut tables[key.sheet]
            && let Some(value) = cache.get(&key)
        {
            let mut cell = if mode == Projection::Numbers {
                let Atom::Number(n) = value else { continue };
                Cell {
                    number: Some(*n),
                    right: true,
                    ..Default::default()
                }
            } else {
                display(value, sources[&key], &mut output)
            };
            cell.header = table.header(key.index / COLS, key.index % COLS);
            table.cells.insert(key.index, cell);
        }
    }
    by_board(boards, tables)
}

/// A reading card needs the upper-left corner of one sheet. Build the name
/// index across the note once, then evaluate only those cells and their
/// dependencies. Other sheets can contain large, unrelated formulas.
pub(crate) fn corner(boards: &[&[Value]], target: &Value) -> Option<Table> {
    let elements: Vec<_> = boards.iter().flat_map(|b| b.iter()).collect();
    let sheet = elements.iter().position(|&e| std::ptr::eq(e, target))?;
    let mut book = Workbook::new(boards);
    let table = book.tables.get(sheet)?.as_ref()?;
    let (rows, cols) = (table.rows.min(4), table.cols.min(4));
    let roots = (0..rows).flat_map(|r| {
        (0..cols).map(move |c| Key {
            sheet,
            index: r * COLS + c,
        })
    });
    let mut cache = Cache::new();
    book.calculate(
        roots.clone(),
        &mut cache,
        |k| match stored_cell(elements[k.sheet], k.index / COLS, k.index % COLS)? {
            Value::String(s) => Some(Cow::Borrowed(s)),
            Value::Number(n) => Some(Cow::Owned(n.to_string())),
            _ => None,
        },
        100_000,
    );
    let mut result = book.tables[sheet].take()?;
    result.rows = rows;
    result.cols = cols;
    let mut budget = MAX_INPUT;
    for key in roots {
        if let Some(value) = cache.get(&key) {
            let (r, c) = (key.index / COLS, key.index % COLS);
            let raw = stored_cell(target, r, c)
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut cell = display(value, raw, &mut budget);
            cell.header = result.header(r, c);
            result.cells.insert(key.index, cell);
        }
    }
    Some(result)
}

#[cfg(test)]
mod number_tests {
    use super::*;

    #[test]
    fn integer_grouping_matches_the_decimal_formatter_at_digit_boundaries() {
        for power in 0..=12 {
            let base = 10_i64.pow(power);
            for value in [(base - 1).max(1), base, base + 1] {
                for n in [value as f64, -(value as f64)] {
                    assert_eq!(number_text(n), significant_digits(n), "{n}");
                }
            }
        }
        assert_eq!(number_text(-0.), "0");
        assert_eq!(number_text(-123_456.), "-123\u{a0}456");
        assert_eq!(
            number_text(1_234_567_890_125.),
            "1\u{a0}234\u{a0}567\u{a0}890\u{a0}130"
        );
        assert_eq!(number_text(-1.25), "-1,25");
        assert_eq!(number_text(1e15), "1E15");
    }

    #[test]
    fn numeric_input_preserves_grouping_rules_and_unparseable_text() {
        for raw in [
            " +1234.5 ",
            "12345e-1",
            "1 234.5",
            "1\u{a0}234.5",
            "1\u{202f}234,5",
        ] {
            assert!(
                matches!(input(raw), Atom::Number(n) if n == 1234.5),
                "{raw}"
            );
        }
        for raw in [" 1 23,4 ", "2 300 40", "1,2.3", " Пример, текст ", "  "] {
            assert!(matches!(input(raw), Atom::Text(s) if &*s == raw), "{raw}");
        }
        assert!(matches!(input("'1,234"), Atom::Text(s) if &*s == "1,234"));
    }
}
