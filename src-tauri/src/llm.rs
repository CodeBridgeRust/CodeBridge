/// Модуль интеграции внешних нейросетей по API
///
/// Поддерживаются OpenAI- и Anthropic-совместимые эндпоинты: стандартные
/// провайдеры и любые кастомные (свой URL + API-ключ). Конфигурация хранится
/// в JSON-файле в каталоге настроек приложения, поэтому бэкенд видит её при
/// транспиляции без участия фронтенда.
use log::{info, warn};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager};

/// Имя файла конфигурации в каталоге настроек приложения
const CONFIG_FILE: &str = "llm-config.json";

/// Системный промпт проверки соединения
const PROBE_SYSTEM: &str = "Ты — тестовый эндпоинт. Ответь одним словом: pong.";

/// Системный промпт доработки результата транспиляции
const REFINE_SYSTEM: &str = concat!(
    "Ты — постпроцессор транспилятора CodeBridge. Ниже: исходный код на одном языке ",
    "и его автоматический перевод на другой язык. Улучши перевод: исправь ",
    "синтаксические и семантические огрехи, приведи код к идиоматичному стилю ",
    "целевого языка. Полностью сохрани логику и поведение исходной программы, ",
    "не добавляй новых функций. Ответь ТОЛЬКО исправленным кодом: без ",
    "markdown-ограждений, без пояснений и комментариев о проделанной работе."
);

/// Настройки подключения к нейросети
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmConfig {
    /// Использовать ИИ для улучшения транспиляции
    pub enabled: bool,
    /// Провайдер: "openai" | "anthropic"
    pub provider: String,
    /// Базовый URL API (или полный endpoint)
    pub base_url: String,
    /// API-ключ (может быть пустым для локальных эндпоинтов)
    pub api_key: String,
    /// Имя модели
    pub model: String,
    /// Уровень размышления: "off" | "low" | "medium" | "high"
    pub reasoning: String,
    /// Разрешить передачу изображений модели (зрение)
    pub vision: bool,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: "openai".to_string(),
            base_url: String::new(),
            api_key: String::new(),
            model: String::new(),
            reasoning: "medium".to_string(),
            vision: false,
        }
    }
}

/// Результат проверки подключения
#[derive(Debug, Serialize)]
pub struct LlmCheckResult {
    pub ok: bool,
    pub message: String,
}

/// Результат чат-запроса
#[derive(Debug, Clone, Default)]
pub struct ChatResult {
    /// Ответ модели (код/текст)
    pub content: String,
    /// Цепочка рассуждения модели (reasoning/thinking), если модель её отдаёт
    pub reasoning: String,
}

/// Результат ручной ИИ-оптимизации результата транспиляции
#[derive(Debug, Serialize)]
pub struct RefineResult {
    /// Итоговый код
    pub output: String,
    /// Цепочка рассуждения модели (может быть пустой)
    pub reasoning: String,
    /// Была ли применена доработка (код изменился)
    pub applied: bool,
    /// Пояснение для UI
    pub note: String,
}

// ---------------------------------------------------------------------------
// Хранение конфигурации
// ---------------------------------------------------------------------------

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("Не удалось определить каталог конфигурации: {e}"))?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Не удалось создать каталог конфигурации: {e}"))?;
    Ok(dir.join(CONFIG_FILE))
}

/// Текущая конфигурация LLM (значения по умолчанию, если файла нет)
#[tauri::command]
pub fn llm_get_config(app: AppHandle) -> LlmConfig {
    let path = match config_path(&app) {
        Ok(path) => path,
        Err(e) => {
            warn!("{e}");
            return LlmConfig::default();
        }
    };

    match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_else(|e| {
            warn!("Не удалось прочитать конфиг LLM ({e}), используются значения по умолчанию");
            LlmConfig::default()
        }),
        Err(_) => LlmConfig::default(),
    }
}

/// Сохранение конфигурации LLM
#[tauri::command]
pub fn llm_save_config(app: AppHandle, config: LlmConfig) -> Result<String, String> {
    let path = config_path(&app)?;
    let raw = serde_json::to_string_pretty(&config)
        .map_err(|e| format!("Ошибка сериализации конфига LLM: {e}"))?;
    std::fs::write(&path, raw).map_err(|e| format!("Ошибка записи конфига LLM: {e}"))?;
    info!("Конфигурация LLM сохранена: {:?}", path);
    Ok(path.to_string_lossy().to_string())
}

// ---------------------------------------------------------------------------
// Запросы к API
// ---------------------------------------------------------------------------

/// Нормализация URL: принимает и базовый адрес, и полный endpoint
fn normalize_endpoint(base_url: &str, provider: &str) -> Result<String, String> {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("Не указан URL API".to_string());
    }
    if provider == "anthropic" {
        if base.ends_with("/v1/messages") {
            Ok(base.to_string())
        } else {
            Ok(format!("{base}/v1/messages"))
        }
    } else if base.ends_with("/chat/completions") {
        Ok(base.to_string())
    } else {
        Ok(format!("{base}/chat/completions"))
    }
}

/// Уровень размышления -> reasoning_effort (OpenAI-совместимые API)
fn openai_reasoning(level: &str) -> Option<String> {
    match level {
        "low" | "medium" | "high" => Some(level.to_string()),
        _ => None,
    }
}

/// Уровень размышления -> бюджет thinking-блока (Anthropic, токены)
fn anthropic_budget(level: &str) -> Option<u64> {
    match level {
        "low" => Some(2_048),
        "medium" => Some(8_192),
        "high" => Some(16_384),
        _ => None,
    }
}

/// Разбор data-URL вида `data:<mime>;base64,<data>`
fn parse_data_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let (mime, encoding) = meta.split_once(';')?;
    if encoding != "base64" {
        return None;
    }
    Some((mime.to_string(), data.to_string()))
}

/// Контент пользовательского сообщения: текст, либо блоки текста и изображений,
/// если включено зрение и переданы картинки
fn build_user_content(config: &LlmConfig, text: &str, images: &[String]) -> serde_json::Value {
    if config.vision && !images.is_empty() {
        let is_anthropic = config.provider == "anthropic";
        let mut blocks = vec![serde_json::json!({ "type": "text", "text": text })];
        for image in images {
            if is_anthropic {
                if let Some((mime, data)) = parse_data_url(image) {
                    blocks.push(serde_json::json!({
                        "type": "image",
                        "source": { "type": "base64", "media_type": mime, "data": data }
                    }));
                }
            } else {
                blocks.push(serde_json::json!({
                    "type": "image_url",
                    "image_url": { "url": image }
                }));
            }
        }
        serde_json::Value::Array(blocks)
    } else {
        serde_json::json!(text)
    }
}

/// Тело запроса с учётом провайдера, лимита токенов и уровня размышления
fn build_request_body(
    config: &LlmConfig,
    system: &str,
    user: &str,
    images: &[String],
    max_tokens: u64,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "model": config.model.trim(),
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": build_user_content(config, user, images) },
        ],
    });

    if config.provider == "anthropic" {
        if let Some(budget) = anthropic_budget(&config.reasoning) {
            body["thinking"] = serde_json::json!({ "type": "enabled", "budget_tokens": budget });
            // Anthropic требует max_tokens больше бюджета размышления
            body["max_tokens"] = serde_json::json!(budget.saturating_add(max_tokens));
        } else {
            body["max_tokens"] = serde_json::json!(max_tokens);
        }
    } else {
        body["max_tokens"] = serde_json::json!(max_tokens);
        if let Some(effort) = openai_reasoning(&config.reasoning) {
            body["reasoning_effort"] = serde_json::json!(effort);
        }
    }

    body
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars).collect();
        format!("{cut}…")
    }
}

/// Разбор успешного ответа OpenAI-/Anthropic-совместимого API (не-SSE)
/// в текст ответа и цепочку рассуждения
fn parse_chat_response(text: &str, is_anthropic: bool) -> Result<ChatResult, String> {
    let json: serde_json::Value = serde_json::from_str(text).map_err(|e| {
        format!(
            "Некорректный ответ API: {e} (получено: {})",
            truncate(text, 200)
        )
    })?;

    if let Some(err) = json.get("error") {
        let msg = err
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("неизвестная ошибка");
        return Err(format!("Ошибка API: {msg}"));
    }

    let mut result = ChatResult::default();

    if is_anthropic {
        if let Some(blocks) = json.get("content").and_then(|v| v.as_array()) {
            for block in blocks {
                match block.get("type").and_then(|v| v.as_str()) {
                    Some("text") => {
                        if let Some(part) = block.get("text").and_then(|v| v.as_str()) {
                            result.content.push_str(part);
                        }
                    }
                    Some("thinking") => {
                        if let Some(part) = block.get("thinking").and_then(|v| v.as_str()) {
                            result.reasoning.push_str(part);
                        }
                    }
                    _ => {}
                }
            }
        }
        return Ok(result);
    }

    // OpenAI-совместимый формат; reasoning-модели могут вернуть пустой content
    let message = json.pointer("/choices/0/message");
    result.content = message
        .and_then(|m| m.get("content"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    // Поле с рассуждением зависит от провайдера/модели
    for key in ["reasoning_content", "reasoning", "thinking"] {
        if let Some(part) = message
            .and_then(|m| m.get(key))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            result.reasoning.push_str(part);
            break;
        }
    }
    Ok(result)
}

/// Обработка одного SSE-события `data:` — возвращает дельты
/// `(это рассуждение?, текст)` и дописывает накопленные части в content/reasoning
fn apply_sse_data(
    data: &str,
    is_anthropic: bool,
    content: &mut String,
    reasoning: &mut String,
) -> Result<Vec<(bool, String)>, String> {
    let json: serde_json::Value = serde_json::from_str(data).map_err(|e| {
        format!(
            "Некорректный SSE-фрагмент: {e} (получено: {})",
            truncate(data, 160)
        )
    })?;

    if let Some(err) = json.get("error") {
        let msg = err
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("неизвестная ошибка");
        return Err(format!("Ошибка API: {msg}"));
    }

    let mut deltas = Vec::new();

    if is_anthropic {
        // Нас интересуют только дельты контента и thinking-блоков
        let is_delta = json.get("type").and_then(|v| v.as_str()) == Some("content_block_delta");
        if is_delta {
            let delta = json.get("delta");
            match delta.and_then(|d| d.get("type")).and_then(|v| v.as_str()) {
                Some("text_delta") => {
                    if let Some(part) = delta.and_then(|d| d.get("text")).and_then(|v| v.as_str()) {
                        content.push_str(part);
                        deltas.push((false, part.to_string()));
                    }
                }
                Some("thinking_delta") => {
                    if let Some(part) = delta
                        .and_then(|d| d.get("thinking"))
                        .and_then(|v| v.as_str())
                    {
                        reasoning.push_str(part);
                        deltas.push((true, part.to_string()));
                    }
                }
                _ => {}
            }
        }
        return Ok(deltas);
    }

    // OpenAI-совместимые стримы: дельты в choices[0].delta
    if let Some(choice) = json.pointer("/choices/0") {
        let delta = choice.get("delta").or_else(|| choice.get("message"));
        if let Some(delta) = delta {
            if let Some(part) = delta.get("content").and_then(|v| v.as_str()) {
                if !part.is_empty() {
                    content.push_str(part);
                    deltas.push((false, part.to_string()));
                }
            }
            for key in ["reasoning_content", "reasoning", "thinking"] {
                if let Some(part) = delta
                    .get(key)
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    reasoning.push_str(part);
                    deltas.push((true, part.to_string()));
                    break;
                }
            }
        }
    }
    Ok(deltas)
}

/// Выполнение чат-запроса к настроенному провайдеру со стримингом.
/// Дельты цепочки рассуждения по мере поступления передаются в `on_reasoning`.
/// Если сервер отвечает одним JSON (без SSE), результат разбирается как есть.
async fn chat_complete(
    config: &LlmConfig,
    system: &str,
    user: &str,
    images: &[String],
    max_tokens: u64,
    timeout_secs: u64,
    on_reasoning: Option<&(dyn Fn(&str) + Sync)>,
) -> Result<ChatResult, String> {
    if config.model.trim().is_empty() {
        return Err("Не указана модель".to_string());
    }
    let endpoint = normalize_endpoint(&config.base_url, &config.provider)?;
    let is_anthropic = config.provider == "anthropic";

    let client = reqwest::Client::builder()
        // Таймаут покрывает весь запрос; для длинных размышлений вызывающий
        // код передаёт запас по времени
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("Ошибка создания HTTP-клиента: {e}"))?;

    let mut body = build_request_body(config, system, user, images, max_tokens);
    body["stream"] = serde_json::json!(true);

    // Часть OpenAI-совместимых API (reasoning-модели) отвергает max_tokens —
    // при такой ошибке повторяем запрос с max_completion_tokens
    let mut use_completion_tokens = false;

    loop {
        let mut request_body = body.clone();
        if use_completion_tokens {
            let tokens = request_body
                .get("max_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(max_tokens);
            if let Some(map) = request_body.as_object_mut() {
                map.remove("max_tokens");
            }
            request_body["max_completion_tokens"] = serde_json::json!(tokens);
        }

        let mut request = client.post(&endpoint).json(&request_body);
        if is_anthropic {
            request = request
                .header("x-api-key", config.api_key.trim())
                .header("anthropic-version", "2023-06-01");
        } else if !config.api_key.trim().is_empty() {
            request = request.header("Authorization", format!("Bearer {}", config.api_key.trim()));
        }

        let mut response = request
            .send()
            .await
            .map_err(|e| format!("Ошибка запроса к {endpoint}: {e}"))?;

        let status = response.status();

        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            if !is_anthropic
                && !use_completion_tokens
                && status.as_u16() == 400
                && text.to_lowercase().contains("max_tokens")
            {
                use_completion_tokens = true;
                continue;
            }
            return Err(format!(
                "HTTP {}: {}",
                status.as_u16(),
                truncate(&text, 300)
            ));
        }

        // Стриминговый ответ (SSE) — собираем дельты по частям
        let is_sse = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.contains("event-stream"))
            .unwrap_or(false);

        if !is_sse {
            let text = response.text().await.unwrap_or_default();
            return parse_chat_response(&text, is_anthropic);
        }

        let mut buf = String::new();
        let mut result = ChatResult::default();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    buf.push_str(&String::from_utf8_lossy(&chunk));
                    // SSE-события разделены переводом строки; данные — в `data:`
                    while let Some(pos) = buf.find('\n') {
                        let line: String = buf[..pos].trim_end_matches('\r').to_string();
                        buf.drain(..pos + 1);
                        let data = match line.strip_prefix("data:") {
                            Some(d) => d.trim(),
                            None => continue,
                        };
                        if data.is_empty() || data == "[DONE]" {
                            continue;
                        }
                        let deltas = apply_sse_data(
                            data,
                            is_anthropic,
                            &mut result.content,
                            &mut result.reasoning,
                        )?;
                        if let Some(cb) = on_reasoning {
                            for (is_reasoning, text) in deltas {
                                if is_reasoning {
                                    cb(&text);
                                }
                            }
                        }
                    }
                }
                Ok(None) => break,
                Err(e) => return Err(format!("Ошибка чтения потока {endpoint}: {e}")),
            }
        }

        return Ok(result);
    }
}

// ---------------------------------------------------------------------------
// Команды и использование при транспиляции
// ---------------------------------------------------------------------------

/// Проверка подключения к нейросети с текущими параметрами из UI
#[tauri::command]
pub async fn llm_check_connection(config: LlmConfig) -> LlmCheckResult {
    let mut probe = config.clone();
    // Связность проверяем без размышления — быстрый и экономный запрос
    probe.reasoning = "off".to_string();

    match chat_complete(&probe, PROBE_SYSTEM, "ping", &[], 16, 30, None).await {
        Ok(result) if result.content.trim().is_empty() && result.reasoning.trim().is_empty() => {
            LlmCheckResult {
                ok: false,
                message: "Эндпоинт ответил пустым сообщением".to_string(),
            }
        }
        Ok(_) => LlmCheckResult {
            ok: true,
            message: "Подключение установлено".to_string(),
        },
        Err(message) => LlmCheckResult { ok: false, message },
    }
}

/// Убирает markdown-ограждения, если модель всё-таки вернула код в ```-блоке
fn strip_code_fences(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.starts_with("```") {
        let mut result: Vec<&str> = Vec::new();
        let mut in_block = false;
        for line in trimmed.lines() {
            if !in_block {
                if line.starts_with("```") {
                    in_block = true;
                }
                continue;
            }
            if line.trim_end() == "```" {
                break;
            }
            result.push(line);
        }
        if in_block {
            return result.join("\n");
        }
    }
    text.to_string()
}

/// Ручная ИИ-оптимизация результата транспиляции (вызывается кнопкой UI).
/// Ошибки конфигурации и сети возвращаются как Err — фронтенд показывает их
/// пользователю; дельты цепочки рассуждения стримятся через `on_reasoning`.
pub async fn refine_output(
    app: &AppHandle,
    source: &str,
    from_lang: &str,
    to_lang: &str,
    output: &str,
    on_reasoning: Option<&(dyn Fn(&str) + Sync)>,
) -> Result<RefineResult, String> {
    let config = llm_get_config(app.clone());

    if !config.enabled {
        return Err("ИИ выключен в настройках".to_string());
    }
    if output.trim().is_empty() {
        return Err("Пустой результат транспиляции — нечего оптимизировать".to_string());
    }
    if config.base_url.trim().is_empty() || config.model.trim().is_empty() {
        return Err("Укажите URL API и модель в настройках ИИ".to_string());
    }

    let user = format!(
        "Язык-источник: {from_lang}\nЦелевой язык: {to_lang}\n\n=== Исходный код ===\n{source}\n\n=== Результат транспиляции ===\n{output}"
    );

    let chat = chat_complete(&config, REFINE_SYSTEM, &user, &[], 8_192, 240, on_reasoning).await?;
    let cleaned = strip_code_fences(&chat.content);
    if cleaned.trim().is_empty() {
        return Err("ИИ вернул пустой ответ".to_string());
    }

    let applied = cleaned.trim() != output.trim();
    info!(
        "ИИ-оптимизация выполнена ({} -> {}, модель {})",
        from_lang,
        to_lang,
        config.model.trim()
    );

    Ok(RefineResult {
        output: cleaned,
        reasoning: chat.reasoning,
        applied,
        note: format!("ИИ-оптимизация: {}", config.model.trim()),
    })
}

/// Команда для фронтенда: оптимизация результата с стримом рассуждений.
/// Дельты chain-of-thought рассылаются событием `llm-reasoning`.
#[tauri::command]
pub async fn llm_refine(
    app: AppHandle,
    source: String,
    from_lang: String,
    to_lang: String,
    output: String,
) -> Result<RefineResult, String> {
    let on_reasoning = |delta: &str| {
        let _ = app.emit("llm-reasoning", delta.to_string());
    };
    refine_output(
        &app,
        &source,
        &from_lang,
        &to_lang,
        &output,
        Some(&on_reasoning),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_openai_endpoints() {
        assert_eq!(
            normalize_endpoint("https://api.openai.com/v1", "openai").unwrap(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            normalize_endpoint("https://example.com/v1/chat/completions/", "openai").unwrap(),
            "https://example.com/v1/chat/completions"
        );
    }

    #[test]
    fn normalizes_anthropic_endpoints() {
        assert_eq!(
            normalize_endpoint("https://api.anthropic.com", "anthropic").unwrap(),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            normalize_endpoint("https://proxy.local/v1/messages", "anthropic").unwrap(),
            "https://proxy.local/v1/messages"
        );
    }

    #[test]
    fn empty_url_is_rejected() {
        assert!(normalize_endpoint("   ", "openai").is_err());
    }

    #[test]
    fn strips_markdown_fences() {
        assert_eq!(
            strip_code_fences("```python\nprint(1)\nprint(2)\n```"),
            "print(1)\nprint(2)"
        );
        assert_eq!(strip_code_fences("print(1)"), "print(1)");
    }

    #[test]
    fn parses_openai_response() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"pong"}}]}"#;
        assert_eq!(parse_chat_response(body, false).unwrap().content, "pong");
    }

    #[test]
    fn parses_openai_reasoning_response() {
        let body =
            r#"{"choices":[{"message":{"content":"print(1)","reasoning_content":"Думаем..."}}]}"#;
        let result = parse_chat_response(body, false).unwrap();
        assert_eq!(result.content, "print(1)");
        assert_eq!(result.reasoning, "Думаем...");
    }

    #[test]
    fn parses_anthropic_response() {
        let body =
            r#"{"content":[{"type":"thinking","thinking":"..."},{"type":"text","text":"pong"}]}"#;
        let result = parse_chat_response(body, true).unwrap();
        assert_eq!(result.content, "pong");
        assert_eq!(result.reasoning, "...");
    }

    #[test]
    fn parses_api_error() {
        let body = r#"{"error":{"message":"invalid api key"}}"#;
        let err = parse_chat_response(body, false).unwrap_err();
        assert!(err.contains("invalid api key"));
    }

    #[test]
    fn applies_openai_sse_deltas() {
        let mut content = String::new();
        let mut reasoning = String::new();
        let deltas = apply_sse_data(
            r#"{"choices":[{"delta":{"reasoning_content":"Хм...","content":""}}]}"#,
            false,
            &mut content,
            &mut reasoning,
        )
        .unwrap();
        assert_eq!(deltas, vec![(true, "Хм...".to_string())]);
        assert_eq!(reasoning, "Хм...");

        let deltas = apply_sse_data(
            r#"{"choices":[{"delta":{"content":"print(1)"}}]}"#,
            false,
            &mut content,
            &mut reasoning,
        )
        .unwrap();
        assert_eq!(deltas, vec![(false, "print(1)".to_string())]);
        assert_eq!(content, "print(1)");
    }

    #[test]
    fn applies_anthropic_sse_deltas() {
        let mut content = String::new();
        let mut reasoning = String::new();
        let deltas = apply_sse_data(
            r#"{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"Думаю"}}"#,
            true,
            &mut content,
            &mut reasoning,
        )
        .unwrap();
        assert_eq!(deltas, vec![(true, "Думаю".to_string())]);

        let deltas = apply_sse_data(
            r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"pong"}}"#,
            true,
            &mut content,
            &mut reasoning,
        )
        .unwrap();
        assert_eq!(deltas, vec![(false, "pong".to_string())]);
        assert_eq!(content, "pong");
    }

    #[test]
    fn sse_error_event_is_reported() {
        let mut content = String::new();
        let mut reasoning = String::new();
        let err = apply_sse_data(
            r#"{"error":{"message":"overloaded"}}"#,
            false,
            &mut content,
            &mut reasoning,
        )
        .unwrap_err();
        assert!(err.contains("overloaded"));
    }
}
