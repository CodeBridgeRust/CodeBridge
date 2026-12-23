//! Библиотечный мост C ↔ Rust: плагины базовых стандартных библиотек и
//! постобработка сгенерированного кода.
//!
//! `rust-generator` транслирует конструкции языка, но оставляет вызовы
//! библиотечных функций как есть (`printf(...)`, `sqrt(...)`, `malloc(...)`).
//! Этот модуль — «связующий слой»:
//!
//! - сканирует `#include`-строки исходного C-кода и вызовы в сгенерированном
//!   Rust-коде, определяя, какие библиотеки реально нужны;
//! - переписывает вызовы в Rust-идиомы: `printf("…%d…", x)` →
//!   `println!("…{}…", x)` (форматные спецификаторы и C-escape'ы
//!   конвертируются), `puts("…")` → `println!("…")`;
//! - inject'ит helper-функции для того, что не выражается макросами:
//!   `malloc`/`free`/`calloc`/`realloc`/`exit` (stdlib), `sqrt`/`pow`/…
//!   (math), `strlen`/`strcpy`/`strcmp` (string).
//!
//! Helper'и используют полностью квалифицированные пути, поэтому ни одной
//! `use`-строки генерируемый файл не требует.

/// Отчёт о работе моста: какие библиотеки задействованы и какие
/// переписывания выполнены (для панели/диагностики).
#[derive(Debug, Default, Clone)]
pub struct BridgeReport {
    /// Заголовки из `#include` исходного кода.
    pub includes: Vec<String>,
    /// Библиотеки, функции которых попали в сгенерированный код.
    pub libraries: Vec<String>,
    /// Выполненные переписывания вызовов (`printf → println!` и т.п.).
    pub rewrites: Vec<String>,
}

/// Результат постобработки: код + отчёт.
pub struct BridgeOutput {
    pub code: String,
    pub report: BridgeReport,
}

/// Прогоняет сгенерированный Rust-код через библиотечный мост.
///
/// `includes` — имена заголовков из `#include` исходного C-кода
/// (см. `parsers::c_native::CNativeParser::strip_directives`).
pub fn bridge(code: &str, includes: &[String]) -> BridgeOutput {
    let mut report = BridgeReport {
        includes: includes.to_vec(),
        ..Default::default()
    };

    let mut code = code.to_string();

    // 1. printf / puts → println!
    code = rewrite_print_calls(&mut code, &mut report.rewrites);

    // 2. Helper-функции для библиотечных вызовов, оставшихся в коде.
    let helpers = collect_helpers(&code);
    for name in &helpers {
        report.libraries.push(library_for(name).to_string());
    }
    report.libraries.sort();
    report.libraries.dedup();
    // Заголовки тоже считаются задействованными библиотеками.
    for inc in &report.includes {
        if let Some(lib) = library_for_header(inc) {
            if !report.libraries.contains(&lib.to_string()) {
                report.libraries.push(lib.to_string());
            }
        }
    }
    report.libraries.sort();
    report.libraries.dedup();

    if !helpers.is_empty() {
        let mut out = String::new();
        out.push_str("// --- helpers: отображение C-библиотек на Rust (codebridge bridge) ---\n");
        for name in &helpers {
            out.push_str(helper_source(name));
            out.push('\n');
        }
        out.push_str(&code);
        code = out;
    }

    BridgeOutput { code, report }
}

// ---------------------------------------------------------------------------
// Определение библиотек по вызовам
// ---------------------------------------------------------------------------

/// Имена helper-функций, которые встречаются в коде как вызовы.
fn collect_helpers(code: &str) -> Vec<&'static str> {
    const NAMES: &[&str] = &[
        // stdlib.h
        "malloc",
        "free",
        "calloc",
        "realloc",
        "exit",
        "atoi",
        // math.h
        "sqrt",
        "pow",
        "fabs",
        "floor",
        "ceil",
        "round",
        "fmod",
        // string.h
        "strlen",
        "strcpy",
        "strcmp",
        "strncpy",
        "memcpy",
        "memset",
    ];

    NAMES
        .iter()
        .copied()
        .filter(|name| call_present(code, name))
        .collect()
}

/// Есть ли в коде вызов `name(`?
fn call_present(code: &str, name: &str) -> bool {
    let bytes = code.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        // Граница идентификатора: предыдущий символ — не [A-Za-z0-9_].
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_';
        if prev_ok && code[i..].starts_with(name) {
            let after = i + name.len();
            let after_ok =
                after >= bytes.len() || !bytes[after].is_ascii_alphanumeric() && bytes[after] != b'_';
            // Пропускаем пробелы до `(`.
            let mut j = after;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            if after_ok && j < bytes.len() && bytes[j] == b'(' {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Какой библиотеке принадлежит функция.
fn library_for(name: &str) -> &'static str {
    match name {
        "malloc" | "free" | "calloc" | "realloc" | "exit" | "atoi" => "stdlib",
        "sqrt" | "pow" | "fabs" | "floor" | "ceil" | "round" | "fmod" => "math",
        "strlen" | "strcpy" | "strcmp" | "strncpy" | "memcpy" | "memset" => "string",
        _ => "other",
    }
}

/// Библиотека для заголовка (`stdio.h` → `stdio` и т.п.).
fn library_for_header(header: &str) -> Option<&'static str> {
    match header {
        "stdio.h" => Some("stdio"),
        "stdlib.h" => Some("stdlib"),
        "math.h" => Some("math"),
        "string.h" => Some("string"),
        "ctype.h" => Some("ctype"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// printf / puts → println!
// ---------------------------------------------------------------------------

/// Переписывает все `printf(FMT, args…)` / `puts(FMT)` в `println!`.
///
/// Возвращает изменённый код; в `rewrites` кладёт человекочитаемые записи о
/// каждом переписывании.
fn rewrite_print_calls(code: &mut String, rewrites: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code.as_str();

    while let Some(pos) = find_print_start(rest) {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];

        // `printf(` или `puts(`
        let (fname, after_name) = if let Some(r) = rest.strip_prefix("printf(") {
            ("printf", r)
        } else {
            ("puts", rest.strip_prefix("puts(").unwrap_or(rest))
        };

        // Разбор аргументов: формат — строковый литерал `c?"…"` c возможным
        // `.as_ptr()`, затем аргументы до закрывающей скобки.
        match parse_print_args(after_name) {
            Some(ParsedPrint {
                fmt_raw,
                args,
                end_in_after,
            }) => {
                let consumed = fname.len() + 1 + end_in_after; // `printf(`/`puts(` + `)`
                let fmt = convert_format(&fmt_raw);
                let mut line = String::from("println!(\"");
                line.push_str(&fmt.text);
                line.push('"');

                // Позиционные обёртки для `%s` (массивы char'ов).
                let mut rendered_args: Vec<String> = Vec::new();
                for (i, arg) in args.iter().enumerate() {
                    let wrapped = if fmt.s_slots.get(i).copied().unwrap_or(false) {
                        wrap_s_arg(arg)
                    } else {
                        arg.trim().to_string()
                    };
                    rendered_args.push(wrapped);
                }
                if !rendered_args.is_empty() {
                    line.push_str(&format!(", {}", rendered_args.join(", ")));
                }
                line.push(')');
                line.push(';');

                rewrites.push(format!("{fname} → println!"));
                out.push_str(&line);
                rest = &rest[consumed..];
                // Точка с запятой C-выражения уже внутри `println!(…);`.
                if let Some(r) = rest.strip_prefix(';') {
                    rest = r;
                }
            }
            None => {
                // Не разобрали — оставляем как есть.
                let ch = rest.chars().next().unwrap_or('(');
                out.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
        }
    }

    out.push_str(rest);
    out
}

/// Позиция ближайшего `printf(` / `puts(` в `rest`.
fn find_print_start(rest: &str) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (needle, _) in [("printf(", "printf"), ("puts(", "puts")] {
        if let Some(p) = rest.find(needle) {
            // Граница идентификатора слева.
            if p == 0
                || !rest.as_bytes()[p - 1].is_ascii_alphanumeric()
                    && rest.as_bytes()[p - 1] != b'_'
            {
                best = Some(match best {
                    Some(b) => b.min(p),
                    None => p,
                });
            }
        }
    }
    best
}

struct ParsedPrint {
    /// Тело строкового литерала формата (между кавычками, с escape'ами).
    fmt_raw: String,
    /// Остальные аргументы (тексты, срез исходного кода).
    args: Vec<String>,
    /// Позиция сразу после закрывающей `)` — в координатах строки,
    /// переданной в `parse_print_args` (т.е. после `printf(`/`puts(`).
    end_in_after: usize,
}

/// Разбирает аргументы `printf(`/`puts(`: формат + хвост до `)`.
fn parse_print_args(after: &str) -> Option<ParsedPrint> {
    let bytes = after.as_bytes();
    let mut i = 0usize;

    // Пропуск пробелов.
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }

    // Префикс кодировки `c` / `L` / `u8` / `U` / `u` перед кавычкой.
    let quote = *bytes.get(i)?;
    if quote != b'"' {
        // Возможный `c"…"`:
        if after[i..].starts_with("c\"") {
            i += 1;
        } else {
            return None;
        }
    }
    // Открывающая кавычка.
    if *bytes.get(i)? != b'"' {
        return None;
    }
    i += 1;

    // Чтение тела до закрывающей кавычки (с учётом escape'ов).
    let mut fmt_raw = String::new();
    loop {
        let b = *bytes.get(i)?;
        match b {
            b'"' => {
                i += 1;
                break;
            }
            b'\\' => {
                let esc = bytes.get(i + 1).copied().unwrap_or(b'\\');
                fmt_raw.push('\\');
                fmt_raw.push(esc as char);
                i += 2;
            }
            _ => {
                fmt_raw.push(b as char);
                i += 1;
            }
        }
    }

    // Хвостовая часть: `[.as_ptr()] , args… )`.
    let tail_start = i;
    // Пропускаем `.as_ptr()` если есть.
    let mut j = tail_start;
    while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
        j += 1;
    }
    if after[j..].starts_with(".as_ptr()") {
        j += ".as_ptr()".len();
    }

    // Чтение до закрывающей скобки с учётом вложенных скобок/строк/символов.
    let mut depth = 1i32;
    let args_start = j;
    let mut k = j;
    let mut args_end = None;
    while k < bytes.len() {
        let b = bytes[k];
        match b {
            b'"' => {
                // Пропускаем строковый литерал целиком.
                k += 1;
                while k < bytes.len() {
                    if bytes[k] == b'\\' {
                        k += 2;
                        continue;
                    }
                    if bytes[k] == b'"' {
                        k += 1;
                        break;
                    }
                    k += 1;
                }
                continue;
            }
            b'\'' => {
                k += 1;
                while k < bytes.len() {
                    if bytes[k] == b'\\' {
                        k += 2;
                        continue;
                    }
                    if bytes[k] == b'\'' {
                        k += 1;
                        break;
                    }
                    k += 1;
                }
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    args_end = Some(k);
                    break;
                }
            }
            _ => {}
        }
        k += 1;
    }
    let args_end = args_end?;

    // Разбивка аргументов по запятым верхнего уровня.
    let mut args: Vec<String> = Vec::new();
    let segment = &after[args_start..args_end];
    let mut d = 0i32;
    let mut cur = String::new();
    let mut in_str = false;
    let mut in_char = false;
    let mut prev_esc = false;
    for ch in segment.chars() {
        if in_str || in_char {
            cur.push(ch);
            if prev_esc {
                prev_esc = false;
            } else if ch == '\\' {
                prev_esc = true;
            } else if (in_str && ch == '"') || (in_char && ch == '\'') {
                in_str = false;
                in_char = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_str = true;
                cur.push(ch);
            }
            '\'' => {
                in_char = true;
                cur.push(ch);
            }
            '(' => {
                d += 1;
                cur.push(ch);
            }
            ')' => {
                d -= 1;
                cur.push(ch);
            }
            ',' if d == 0 => {
                // Ведущая/пустая сегментация (например, после формата)
                // аргументом не считается.
                if !cur.trim().is_empty() {
                    args.push(cur.trim().to_string());
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        args.push(cur.trim().to_string());
    }

    Some(ParsedPrint {
        fmt_raw,
        args,
        end_in_after: args_end + 1,
    })
}

/// Обёртка аргумента для `%s`: массив `char`'ов → отображаемая C-строка.
fn wrap_s_arg(arg: &str) -> String {
    let t = arg.trim();
    // Только «голый» идентификатор (типичный char-буфер/массив).
    let bare = !t.is_empty()
        && t.chars().next().map_or(false, |c| c.is_ascii_alphabetic() || c == '_')
        && t
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_');
    if bare {
        format!(
            "std::ffi::CStr::from_bytes_until_nul(&{t}.map(|b| b as u8))\n                 \
             .map(|c| c.to_string_lossy())\n                 \
             .unwrap_or_default()"
        )
    } else {
        t.to_string()
    }
}

// ---------------------------------------------------------------------------
// Конвертация формата printf → Rust
// ---------------------------------------------------------------------------

struct ConvertedFormat {
    /// Тело Rust-строкового литерала (с escape'ами).
    text: String,
    /// Позиционные слоты `%s` (индекс аргумента → true).
    s_slots: Vec<bool>,
}

/// Конвертирует тело строкового литерала printf-формата в Rust-формат:
/// C-escape'и → Rust-escape'ы, спецификаторы `%…` → `{}`, `%%` → `%`.
fn convert_format(fmt_raw: &str) -> ConvertedFormat {
    // 1. Rust-unescape: сырой текст литерала → значения символов C-строки.
    let value = rust_unescape(fmt_raw);
    // 2. C-decode: escape-последовательности C (`\n` и т.п.) → символы.
    let chars = c_decode(&value);
    // 3. Обход: спецификаторы → `{}`, escape'ы → Rust-escape при выводе.
    let mut text = String::new();
    let mut s_slots: Vec<bool> = Vec::new();
    let mut cs = chars.iter().peekable();
    while let Some(&c) = cs.next() {
        if c != '%' {
            text.push_str(&rust_escape_char(c));
            continue;
        }
        // `%%` → литеральный `%`.
        if cs.peek() == Some(&&'%') {
            cs.next();
            text.push('%');
            continue;
        }
        // Флаги, ширина, точность, length-модификаторы.
        let mut width_star = false;
        let mut prec_star = false;
        let mut precision: Option<String> = None;
        loop {
            match cs.peek() {
                Some(&'-') | Some(&'+') | Some(&' ') | Some(&'0') | Some(&'#') | Some(&'\'') => {
                    cs.next();
                }
                Some(&'*') => {
                    width_star = true;
                    cs.next();
                    break;
                }
                Some(ch) if ch.is_ascii_digit() => {
                    cs.next();
                }
                _ => break,
            }
        }
        if cs.peek() == Some(&&'.') {
            cs.next();
            if cs.peek() == Some(&&'*') {
                prec_star = true;
                cs.next();
            } else {
                let mut digits = String::new();
                while cs.peek().map_or(false, |ch| ch.is_ascii_digit()) {
                    digits.push(*cs.next().unwrap());
                }
                if !digits.is_empty() {
                    precision = Some(digits);
                }
            }
        }
        while cs
            .peek()
            .map_or(false, |ch| matches!(ch, 'h' | 'l' | 'q' | 'j' | 'z' | 't'))
        {
            cs.next();
        }
        // Символ конверсии.
        let conv = cs.next().copied().unwrap_or('d');
        // `*`-ширина/точность съедают по аргументу.
        if width_star {
            s_slots.push(false); // слот без обёртки
        }
        if prec_star {
            s_slots.push(false);
        }
        if conv == 'n' {
            // `%n` — записанный счётчик; в Rust не имеет аналога, слот пустой.
            continue;
        }
        s_slots.push(conv == 's');
        // Числовые форматы с фиксированной/экспоненциальной точностью
        // соответствуют C-дефолтам (`%f` → 6 знаков после запятой).
        let spec = match conv {
            'f' | 'F' => {
                let p = precision.unwrap_or_else(|| "6".to_string());
                format!("{{:.{p}}}")
            }
            'e' | 'E' => {
                let p = precision.unwrap_or_else(|| "6".to_string());
                format!("{{:.{p}e}}")
            }
            _ => "{}".to_string(),
        };
        text.push_str(&spec);
    }

    // 4. println! сам добавляет перевод строки: хвостовой `\n` убираем.
    if text.ends_with("\\n") {
        text.truncate(text.len() - 2);
    }

    ConvertedFormat { text, s_slots }
}

/// Rust-unescape содержимого строкового литерала: `\\`→`\`, `\n`→LF, `\x41`→'A'…
fn rust_unescape(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('x') => {
                let mut hex = String::new();
                while chars.peek().map_or(false, |h| h.is_ascii_hexdigit()) {
                    hex.push(chars.next().unwrap());
                    if hex.len() == 2 {
                        break;
                    }
                }
                if let Ok(v) = u32::from_str_radix(&hex, 16) {
                    out.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
                }
            }
            Some('u') => {
                if chars.next() == Some('{') {
                    let mut hex = String::new();
                    while let Some(&h) = chars.peek() {
                        if h == '}' {
                            chars.next();
                            break;
                        }
                        hex.push(chars.next().unwrap());
                    }
                    if let Ok(v) = u32::from_str_radix(&hex, 16) {
                        out.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
                    }
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// C-decode: escape-последовательности C-строки (`\n`, `\t`, `\\`, `\"`,
/// `\x41`, `\0`, …) → реальные символы.
fn c_decode(value: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('a') => out.push('\u{7}'),
            Some('b') => out.push('\u{8}'),
            Some('v') => out.push('\u{B}'),
            Some('f') => out.push('\u{C}'),
            Some('0'..='7') => {
                // Octal escape: первая цифра уже consumed, добираем две.
                let mut value = (c as u8 - b'0') as u32;
                for _ in 0..2 {
                    match chars.peek() {
                        Some(d) if ('0'..='7').contains(d) => {
                            value = value * 8 + (chars.next().unwrap() as u8 - b'0') as u32;
                        }
                        _ => break,
                    }
                }
                out.push(char::from_u32(value & 0xFF).unwrap_or('\u{FFFD}'));
            }
            Some('x') | Some('X') => {
                let mut hex = String::new();
                while chars.peek().map_or(false, |h| h.is_ascii_hexdigit()) {
                    hex.push(chars.next().unwrap());
                }
                if let Ok(v) = u32::from_str_radix(&hex, 16) {
                    out.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Экранирование одного символа для Rust-строкового литерала.
fn rust_escape_char(c: char) -> String {
    match c {
        '\n' => "\\n".to_string(),
        '\t' => "\\t".to_string(),
        '\r' => "\\r".to_string(),
        '\0' => "\\0".to_string(),
        '\\' => "\\\\".to_string(),
        '"' => "\\\"".to_string(),
        '\'' => "\\'".to_string(),
        c if c.is_control() => format!("\\u{{{:x}}}", c as u32),
        c => c.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Helper-функции
// ---------------------------------------------------------------------------

/// Текст helper-функции для `name` (полностью квалифицированные пути).
fn helper_source(name: &str) -> &'static str {
    match name {
        "malloc" => {
            "unsafe fn malloc(size: usize) -> *mut core::ffi::c_void {\n    \
             std::alloc::alloc(\n        std::alloc::Layout::from_size_align(size.max(1), 8).unwrap()\n    ) as *mut core::ffi::c_void\n}\n"
        }
        "free" => {
            "// Размер блока не хранится — освобождение требует Layout;\n\
             // оставляем аллокацию (safe-нет), чтобы вызовы компилировались.\n    \
             unsafe fn free<T>(_ptr: *mut T) {}\n"
        }
        "calloc" => {
            "unsafe fn calloc(count: usize, size: usize) -> *mut core::ffi::c_void {\n    \
             let total = count.saturating_mul(size).max(1);\n    \
             std::alloc::alloc_zeroed(\n        std::alloc::Layout::from_size_align(total, 8).unwrap()\n    ) as *mut core::ffi::c_void\n}\n"
        }
        "realloc" => {
            "// Аппроксимация: новый блок + копирование `size` байт из старого\n\
             // (старый Layout неизвестен).\n    \
             unsafe fn realloc<T>(ptr: *mut T, size: usize) -> *mut core::ffi::c_void {\n    \
             let new_ptr = std::alloc::alloc(\n        std::alloc::Layout::from_size_align(size.max(1), 8).unwrap()\n    );\n    \
             if !ptr.is_null() && size > 0 {\n        core::ptr::copy_nonoverlapping(ptr as *const u8, new_ptr as *mut u8, size);\n    }\n    \
             new_ptr\n}\n"
        }
        "exit" => "fn exit(code: i32) -> ! {\n    std::process::exit(code)\n}\n",
        "atoi" => {
            "fn atoi(s: *const i8) -> i32 {\n    \
             std::ffi::CStr::from_ptr(s).to_str().unwrap_or(\"0\").trim().parse().unwrap_or(0)\n}\n"
        }
        "sqrt" => "fn sqrt(x: f64) -> f64 {\n    x.sqrt()\n}\n",
        "pow" => "fn pow(base: f64, exp: f64) -> f64 {\n    base.powf(exp)\n}\n",
        "fabs" => "fn fabs(x: f64) -> f64 {\n    x.abs()\n}\n",
        "floor" => "fn floor(x: f64) -> f64 {\n    x.floor()\n}\n",
        "ceil" => "fn ceil(x: f64) -> f64 {\n    x.ceil()\n}\n",
        "round" => "fn round(x: f64) -> f64 {\n    x.round()\n}\n",
        "fmod" => "fn fmod(a: f64, b: f64) -> f64 {\n    a % b\n}\n",
        "strlen" => {
            "unsafe fn strlen(s: *const i8) -> usize {\n    \
             std::ffi::CStr::from_ptr(s).to_bytes().len()\n}\n"
        }
        "strcpy" => {
            "unsafe fn strcpy(dst: *mut i8, src: *const i8) -> *mut i8 {\n    \
             let mut i = 0usize;\n    \
             loop {\n        let b = *src.add(i);\n        *dst.add(i) = b;\n        i += 1;\n        \
             if b == 0 {\n            break;\n        }\n    }\n    dst\n}\n"
        }
        "strcmp" => {
            "unsafe fn strcmp(a: *const i8, b: *const i8) -> i32 {\n    \
             let x = std::ffi::CStr::from_ptr(a).to_bytes();\n    \
             let y = std::ffi::CStr::from_ptr(b).to_bytes();\n    \
             use std::cmp::Ordering;\n    \
             match x.cmp(y) {\n        Ordering::Less => -1,\n        Ordering::Equal => 0,\n        Ordering::Greater => 1,\n    }\n}\n"
        }
        "strncpy" => {
            "unsafe fn strncpy(dst: *mut i8, src: *const i8, n: usize) -> *mut i8 {\n    \
             let mut i = 0usize;\n    \
             while i < n {\n        let b = *src.add(i.min(src_len(src)));\n        *dst.add(i) = b;\n        i += 1;\n    }\n    dst\n}\n\n    \
             unsafe fn src_len(s: *const i8) -> usize {\n        std::ffi::CStr::from_ptr(s).to_bytes().len()\n    }\n"
        }
        "memcpy" => {
            "unsafe fn memcpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {\n    \
             core::ptr::copy_nonoverlapping(src, dst, n);\n    dst\n}\n"
        }
        "memset" => {
            "unsafe fn memset(dst: *mut u8, value: i32, n: usize) -> *mut u8 {\n    \
             core::ptr::write_bytes(dst, value as u8, n);\n    dst\n}\n"
        }
        _ => "",
    }
}