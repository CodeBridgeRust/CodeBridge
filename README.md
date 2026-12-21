# illegacy

[License](LICENSE)
[Tauri](https://tauri.app)

![IlLegacy Logo](app-icon.png)

**illegacy** — это инструмент для автоматизированной транспиляции устаревшего кода с языков программирования низкого и среднего уровня в современные высокоуровневые языки. Проект помогает модернизировать легаси-код, сохраняя его логику и структуру, но переводя в более актуальные и поддерживаемые языки.

## Текущий статус

Реализованы две конвейерные линии:

| Цепочка | Схема | Зависимости |
|---------|-------|-------------|
| **C → Python** (legacy) | Docker-сервис `c-parser:5000` → локальный генератор `python_gen` | Docker |
| **C → Rust** (нативная) | вендорный `c-parser` (JSON AST v1.0) → вендорный `rust-generator` → библиотечный мост | только Rust |

- **Входные языки:** C, Fortran (через f2c-сервис)
- **Выходные языки:** Python, Rust
- **Пары в UI:** `C → Python`, `C → Rust`, `Fortran → Python`
- **ИИ по API:** опциональная доработка результата внешними нейросетями (OpenAI/Anthropic-совместимые эндпоинты)

### В разработке:
**Входные языки:**
- PHP
- COBOL

**Выходные языки:**
- Java
- Go

## Внешний вид
### Главная страница приложения
![Главная](mainpage.png)

### Светлая тема
![Светлая тема](light.png)

### Модальное окно настроек
![Настройки](settings.png)

## Цепочка C → Rust

Новая нативная линия не использует Docker: весь конвейер выполняется внутри бэкенда.

```
C-исходник
   │  strip_directives (сбор #include-имён)
   ▼
c-parser (вендорный)  ──►  JSON AST (schema v1.0)
   ▼
rust-generator (вендорный)  ──►  IR  ──►  Rust-код
   ▼
libraries::bridge  ──►  printf → println!, helper-инъекции, отчёт
   ▼
Tauri-команда transpile_c_to_rust  ──►  фронт (подсветка Rust)
```

Оба крейта вендорятся в `src-tauri/vendor/` (зафиксированные ревизии, GPL-3.0) и подключены как path-зависимости через `[workspace] members` в `src-tauri/Cargo.toml`:

- [CodeBridgeRust/c-parser](https://github.com/CodeBridgeRust/c-parser) — C-парсер, выдаёт JSON AST по схеме v1.0;
- [CodeBridgeRust/rust-generator](https://github.com/CodeBridgeRust/rust-generator) — AST → Rust.

Вендорный код пропатчен под реальныне входники: двухтокенный look-ahead, деклараторы (массивы, указатели, параметры-массивы), `for`-init с объявлением, метки, касты с `*`, `sizeof(type)`, нормализация строковых литералов; на стороне генератора — имена параметров, block-scope `let` с определением `mut`, булева «truthiness» без обёртки `!= 0`, нулевая инициализация необъявленных локалей, `sizeof`/`&place`-касты (`addr_of_mut!`), `p = 0` для указателей, fall-through `return 0;`, char-массивы из строковых литералов.

### Поддерживаемые конструкции

- Базовые типы (`int`, `char`, `float`, `double`, …), `typedef`
- Массивы: объявления, инициализация строковыми литералами, нулевая инициализация
- Указатели: объявление, разыменование `*p`, индексация `p[i]`, взятие адреса `&x` → `addr_of_mut!`, касты `(int *)`
- Функции: определение, вызов, параметры с именами, рекурсия
- Управляющие конструкции: `if/else`, `while`, `do-while`, `for` (включая `for (int i = …)`), `switch/case`, `break`, `continue`, `return`
- Операторы: арифметика, сравнения, логика, побитовые, `++`/`--`, тернарный оператор, составные присваивания
- `sizeof`, `malloc`/`free` через helper-инъекции

### Библиотечный мост (C ↔ Rust)

Модуль `src-tauri/src/libraries/` сканирует `#include`-строки и вызовы в сгенерированном коде и переписывает их в Rust-идиомы:

| Библиотека | Функции C | Эквивалент в Rust |
|------------|-----------|------------|
| `stdio.h` | `printf`, `puts` | `println!` (конвертация `%d/%s/%f/%%`, `%f` → `{:.6}`) |
| `math.h` | `sqrt`, `pow`, `fabs`, `floor`, `ceil`, `round`, `fmod` | helper-функции поверх `.sqrt()`, `.powf()` и т.д. |
| `stdlib.h` | `malloc`, `free`, `calloc`, `realloc`, `exit`, `atoi` | helper-функции поверх `std::alloc` / `std::process` |
| `string.h` | `strlen`, `strcpy`, `strcmp`, `strncpy`, `memcpy`, `memset` | helper-функции поверх `CStr` / `core::ptr` |

Helper'и используют полностью квалифицированные пути (`std::alloc::alloc`, `core::ptr::copy_nonoverlapping`), поэтому генерируемому файлу не нужны `use`-строки. Форматные строки `printf` конвертируются полностью: спецификаторы, ширина/точность, length-модификаторы, C-escape'и (`\n`, `\t`, octal/hex).

### Проверка

- `cargo test --workspace` — все тесты зелёные (c-parser: 138; вендорные сьюты генератора; legacy C→Python: 20)
- `tests/raw_c_to_rust.rs` — demo.c проходит всю цепочку, результат компилируется `rustc`, stdout побайтово совпадает с выводом C-программы
- `tests/sweep_experiment.rs` — опросник по 15 входникам: 14/15 компилируются и исполняются

## Цепочка C → Python (legacy)

Программа строит абстрактное синтаксическое дерево (AST) по исходному коду на C (через Docker-сервис) и на его основе генерирует эквивалентный код на Python. Поддерживаются следующие конструкции языка C:

### Типы данных
- Базовые типы (`int`, `float`, `double`, `char`)
- Указатели (с поддержкой многоуровневых указателей)
- Массивы (одномерные и многомерные)
- Структуры (`struct`) с вложенными структурами
- Объединения (`union`) с поддержкой вложенных структур
- Перечисления (`enum`) с явными и автоматическими значениями
- Типы, определенные через `typedef`

### Управляющие конструкции
- Условные операторы: `if`, `if-else`, `if-else if-else` (с поддержкой `elif`)
- Циклы: `while`, `do-while`, `for`
- Оператор выбора: `switch` (транслируется в `match` Python 3.10+)
- Операторы перехода: `break`, `continue`, `return`

### Операторы
- Арифметические: `+`, `-`, `*`, `/`, `%`
- Сравнения: `==`, `!=`, `<`, `>`, `<=`, `>=`
- Логические: `&&`, `||`, `!` (транслируются в `and`, `or`, `not`)
- Побитовые: `&`, `|`, `^`, `<<`, `>>` (с поддержкой в Python)
- Инкремент/декремент: префиксный и постфиксный (`++`, `--`)
- Тернарный оператор: `? :`
- Присваивания: простые и составные (`=`, `+=`, `-=`, и т.д.)

### Работа с памятью и указателями
- Создание указателей (`int *ptr`)
- Разыменование (`*ptr`)
- Взятие адреса (`&var`)
- Арифметика указателей (`ptr + n`, `*(ptr + i)`)
- Указатели на функции
- Двойные и тройные указатели
- Указатели на структуры и доступ к полям (`ptr->field`)

### Функции
- Объявление и определение функций
- Параметры-указатели
- Возвращаемые значения
- Рекурсивные функции

### Стандартная библиотека C
Многие функции стандартной библиотеки C автоматически транслируются в эквиваленты Python:

| Библиотека | Функции C | Эквивалент в Python |
|------------|-----------|---------------------|
| `math.h` | `sin`, `cos`, `tan`, `sqrt`, `pow`, `fabs` и др. | `math.sin()`, `math.cos()` и т.д. |
| `string.h` | `strlen`, `strcpy`, `strcat`, `strcmp` | методы строк Python |
| `stdio.h` | `printf`, `puts`, `scanf`, `fopen`, `fclose` | `print()`, `input()`, `open()` |
| `stdlib.h` | `malloc`, `calloc`, `free`, `atoi`, `rand` | списки Python, `int()`, `random` |
| `ctype.h` | `isalpha`, `isdigit`, `tolower`, `toupper` | методы строк Python |
| `time.h` | `time`, `clock`, `sleep` | `time.time()`, `time.sleep()` |

### Особые случаи
- Инициализация массивов строковыми литералами
- Именованные инициализаторы (designated initializers) для структур
- Вложенные структуры и объединения
- Анонимные структуры и объединения
- Перечисления с явно заданными значениями

## ИИ по API (улучшение транспиляции)

В настройках («Интеграции») доступен тумблер **«ИИ по API»** — подключение нейросети через внешнее API. Когда он включён, результат транспиляции дополнительно дорабатывается моделью; если API недоступен, возвращается результат без доработки (помечается в диагностике). Работает для всех цепочек: C → Python, C → Rust, Fortran → Python.

- **Провайдеры:** OpenAI-совместимый и Anthropic-совместимый — стандартные адреса либо любые кастомные эндпоинты (свой URL + API-ключ; можно указать и полный путь до `/chat/completions` / `/v1/messages`)
- **Проверка подключения:** кнопка «Проверить подключение» с индикатором статуса
- **Уровень размышления:** выключен / низкий / средний / высокий (`reasoning_effort` для OpenAI, thinking-бюджет для Anthropic)
- **Зрение:** вкл/выкл передачи изображений мультимодальной модели
- **Хранение:** `llm-config.json` в каталоге конфигурации приложения; модуль — `src-tauri/src/llm.rs`

## Установка

### Системные требования

- **Rust** 1.70+ (с Cargo)
- **CLI Tauri 2**: `cargo install tauri-cli --locked` (npm не требуется — фронтенд статический)
- **Системные зависимости Tauri** (в зависимости от ОС)
- **Docker** — опционально, только для цепочек C → Python / Fortran → Python и кнопок запуска кода. Цепочка C → Rust работает без Docker.

#### Установка системных зависимостей

**Linux (Ubuntu/Debian):**
```bash
sudo apt update
sudo apt install libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev \
  build-essential curl wget file libssl-dev \
  libayatana-appindicator3-dev librsvg2-dev patchelf
```

**macOS:**
```bash
xcode-select --install
# Остальные зависимости устанавливаются автоматически через brew при необходимости
```

**Windows:**
- Установите [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022) с компонентами "C++ build tools" и "Windows 10 SDK"
- Установите [WebView2](https://developer.microsoft.com/ru-ru/microsoft-edge/webview2/) (обычно предустановлен в Windows 11)

### Клонирование и сборка

```bash
# Клонировать репозиторий
git clone git@gitverse.ru:Fishman/illegacy.git
cd illegacy

# Установить CLI Tauri (однократно)
cargo install tauri-cli --locked

# Запуск проекта (из каталога src-tauri — там tauri.conf.json)
cd src-tauri
cargo tauri dev
```

Фронтенд — статика из `../src`, дев-сервер и npm-сборка не нужны.

### Docker-сервисы (для C → Python / Fortran → Python)

```bash
cd src-tauri/docker
./build.sh    # собрать образы: c-parser, f2c-service, python-service, c-service
./run.sh      # поднять сервисы на портах 5000–5003
```

Без Docker приложение запускается; статус-бар покажет «Docker: не готов», но C → Rust будет работать.

### Структура проекта

```
illegacy/
├── src/                        # Frontend (HTML + CSS + JS, статика)
│   ├── index.html
│   ├── css/
│   └── js/
│       ├── core/               # DOM-ссылки, константы
│       ├── editor/             # Редактор, подсветка
│       ├── features/           # translation, python/c-execution, file-handlers
│       └── ui/                 # терминал, модалки
├── src-tauri/                  # Backend на Rust
│   ├── src/
│   │   ├── main.rs             # Точка входа Tauri
│   │   ├── lib.rs              # Tauri-команды (transpile_c_to_python,
│   │   │                       #   transpile_c_to_rust, статусы)
│   │   ├── ast/                # Определения AST
│   │   ├── parsers/
│   │   │   ├── c_parser/       # Legacy-парсер (Docker-сервис)
│   │   │   └── c_native.rs     # Обёртка вендорного c-parser
│   │   ├── generators/
│   │   │   ├── python_gen.rs   # Генератор Python (legacy)
│   │   │   └── rust_gen.rs     # Обёртка вендорного rust-generator
│   │   ├── libraries/          # Библиотечный мост C ↔ Rust
│   │   ├── docker.rs           # Управление Docker-сервисами
│   │   └── llm.rs              # Интеграция внешних LLM (OpenAI/Anthropic API)
│   ├── vendor/                 # Вендорные крейты (path-зависимости)
│   │   ├── c-parser/           # C-парсер (JSON AST v1.0), GPL-3.0
│   │   └── rust-generator/     # AST → Rust, GPL-3.0
│   ├── docker/                 # Контейнеры с микросервисами
│   │   ├── c-parser/           # Парсер C (порт 5000)
│   │   ├── f2c-service/        # Fortran → C (порт 5001)
│   │   ├── python-service/     # Запуск Python (порт 5002)
│   │   ├── c-service/          # Запуск C (порт 5003)
│   │   ├── build.sh / run.sh   # Сборка/запуск образов (.bat — Windows)
│   ├── capabilities/           # Tauri capabilities
│   ├── gen/                    # Сгенерированные файлы
│   ├── icons/                  # Иконки приложения
│   ├── tests/                  # Тесты
│   │   ├── from_c_to_py_tests.rs   # Legacy C → Python
│   │   ├── raw_c_to_rust.rs        # C → Rust end-to-end (rustc + stdout)
│   │   ├── sweep_experiment.rs     # Опросник по тестовым входникам
│   │   └── dump_codegen.rs         # Отладочная утилита
│   ├── Cargo.toml              # Workspace: members = vendor-крейты
│   ├── Cargo.lock
│   ├── build.rs
│   └── tauri.conf.json         # Конфигурация Tauri
├── .vscode/                    # Настройки VS Code
├── app-icon.png                # Иконка приложения
├── mainpage.png                # Скриншот интерфейса
├── LICENSE                     # Лицензия GPLv3
├── .gitignore
└── README.md
```

## Использование

1. Запустите приложение (`cd src-tauri && cargo tauri dev`)
2. Выберите входной язык (C / Fortran) и выходной (Python / Rust)
3. Загрузите файл с исходным кодом или вставьте его в редактор
4. Нажмите кнопку перевода (или Ctrl+Enter)
5. Получите готовый код; для C → Rust кнопка «Запустить» пока отключена (компиляция сгенерированного кода в UI ещё не заведена)
6. Сохраните файл на устройстве

Для цепочек с Docker поднимите сервисы (`src-tauri/docker/run.sh`) — статус-бар внизу отобразит их готовность.

При включённом «ИИ по API» (Настройки → Интеграции) результат дополнительно улучшает нейросеть — опционально и для всех цепочек; перед переводом можно нажать «Проверить подключение».

## Разработка

### Цепочка C → Rust

1. Парсер: `src-tauri/src/parsers/c_native.rs` (обёртка `CNativeParser::parse` → `{ ast_json, errors, includes }`)
2. Генератор: `src-tauri/src/generators/rust_gen.rs` (обёртка `RustGen::generate` → `{ code, diagnostics, partial }`)
3. Библиотеки: `src-tauri/src/libraries/mod.rs` (`bridge(code, includes)` — переписывания + helper-инъекции + отчёт)
4. Команда бэкенда: `transpile_c_to_rust` в `src-tauri/src/lib.rs`
5. Фронт: пара `c → rust` в `src/js/features/translation.js`, опция в селекте `src/index.html`

Правки вендорных крейтов живут в `src-tauri/vendor/` и переносимы: при обновлении ревизии патчи накладываются заново (см. историю коммитов вендора).

### Добавление нового входного языка

1. Создайте новый микросервис в `docker/new_parser/` (или нативный парсер в `vendor/`)
2. Реализуйте парсер и приведите его вывод к AST
3. Интегрируйте парсер в `src-tauri/src/parsers/`
4. Добавьте Tauri-команду и пару языков во фронтенде

### Добавление нового выходного языка

1. Создайте новый генератор (например, `java_gen.rs`) в `src-tauri/src/generators/`
2. Реализуйте трейт `Generator` для нового языка
3. Добавьте опцию в селект выходного языка и пару в `translation.js`

## Лицензия

Проект распространяется под лицензией GPLv3. Подробнее см. в файле [LICENSE](LICENSE). Вендорные крейты `c-parser` и `rust-generator` также лицензированы GPLv3.

## Вклад в проект

Мы приветствуем вклад в развитие проекта! Если вы хотите помочь:

1. Форкните репозиторий
2. Создайте ветку для вашей функции (`git checkout -b feature/amazing-feature`)
3. Закоммитьте изменения (`git commit -m 'Add some amazing feature'`)
4. Запушьте ветку (`git push origin feature/amazing-feature`)
5. Откройте Pull Request