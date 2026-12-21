/// Модуль интеграции внешних нейросетей по API
///
/// Поддерживаются OpenAI- и Anthropic-совместимые эндпоинты: стандартные
/// провайдеры и любые кастомные (свой URL + API-ключ). Конфигурация хранится
/// в JSON-файле в каталоге настроек приложения, поэтому бэкенд видит её при
/// транспиляции без участия фронтенда.

use log::{info, warn};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

/// Имя файла конфигурации в каталоге настроек приложения
const CONFIG_FILE: &str = "llm-config.json";

/// Системный промпт проверки соединения
const PROBE_SYSTEM: &str = "Ты — тестовый эндпоинт. Ответь одним словом: pong.";

/// Системный промпт доработки результата транспиляции
const REFINE_SYSTEM: &str = concat!(
    "Ты — постпроцессор транспилятора IlLegacy. Ниже: исходный код на одном языке ",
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

/// Результат ИИ-доработки транспиляции
pub struct RefineOutcome {
    /// Итоговый код (доработанный или исходный)
    pub output: String,
    /// Пояснение для диагностики (применена доработка / пропущена / ошибка)
    pub note: Option<String>,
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
    std::fs::write(&path, raw)
        .map_err(|e| format!("Ошибка записи конфига LLM: {e}"))?;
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
            body["thinking"] =
                serde_json::json!({ "type": "enabled", "budget_tokens": budget });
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

/// Разбор успешного ответа OpenAI-/Anthropic-совместимого API в текст
fn parse_chat_response(text: &str, is_anthropic: bool) -> Result<String, String> {
    let json: serde_json::Value = serde_json::from_str(text).map_err(|e| {
        format!("Некорректный ответ API: {e} (получено: {})", truncate(text, 200))
    })?;

    if let Some(err) = json.get("error") {
        let msg = err
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("неизвестная ошибка");
        return Err(format!("Ошибка API: {msg}"));
    }

    if is_anthropic {
        let mut out = String::new();
        if let Some(blocks) = json.get("content").and_then(|v| v.as_array()) {
            for block in blocks {
                if block.get("type").and_then(|v| v.as_str()) == Some("text") {
                    if let Some(part) = block.get("text").and_then(|v| v.as_str()) {
                        out.push_str(part);
                    }
                }
            }
        }
        return Ok(out);
    }

    // OpenAI-совместимый формат; reasoning-модели могут вернуть пустой content
    Ok(json
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string())
}

/// Выполнение чат-запроса к настроенному провайдеру
async fn chat_complete(
    config: &LlmConfig,
    system: &str,
    user: &str,
    images: &[String],
    max_tokens: u64,
    timeout_secs: u64,
) -> Result<String, String> {
    if config.model.trim().is_empty() {
        return Err("Не указана модель".to_string());
    }
    let endpoint = normalize_endpoint(&config.base_url, &config.provider)?;
    let is_anthropic = config.provider == "anthropic";

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("Ошибка создания HTTP-клиента: {e}"))?;

    let body = build_request_body(config, system, user, images, max_tokens);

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
            request =
                request.header("Authorization", format!("Bearer {}", config.api_key.trim()));
        }

        let response = request
            .send()
            .await
            .map_err(|e| format!("Ошибка запроса к {endpoint}: {e}"))?;

        let status = response.status();
        let text = response.text().await.unwrap_or_default();

        if !status.is_success() {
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

        return parse_chat_response(&text, is_anthropic);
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

    match chat_complete(&probe, PROBE_SYSTEM, "ping", &[], 16, 30).await {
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

/// ИИ-доработка результата транспиляции.
/// Если ИИ выключен или не настроен — возвращает исходный результат как есть;
/// ошибки сети/API не важают транспиляцию, а фиксируются в `note`.
pub async fn refine_output(
    app: &AppHandle,
    source: &str,
    from_lang: &str,
    to_lang: &str,
    output: &str,
) -> RefineOutcome {
    let config = llm_get_config(app.clone());

    if !config.enabled {
        return RefineOutcome {
            output: output.to_string(),
            note: None,
        };
    }
    if output.trim().is_empty() {
        return RefineOutcome {
            output: output.to_string(),
            note: None,
        };
    }
    if config.base_url.trim().is_empty() || config.model.trim().is_empty() {
        return RefineOutcome {
            output: output.to_string(),
            note: Some(
                "ИИ включён, но URL или модель не заданы — доработка пропущена".to_string(),
            ),
        };
    }

    let user = format!(
        "Язык-источник: {from_lang}\nЦелевой язык: {to_lang}\n\n=== Исходный код ===\n{source}\n\n=== Результат транспиляции ===\n{output}"
    );

    match chat_complete(&config, REFINE_SYSTEM, &user, &[], 8_192, 180).await {
        Ok(refined) => {
            let cleaned = strip_code_fences(&refined);
            if cleaned.trim().is_empty() {
                RefineOutcome {
                    output: output.to_string(),
                    note: Some("ИИ вернул пустой ответ — оставлен результат транспиляции".to_string()),
                }
            } else {
                info!("ИИ-доработка применена ({} -> {})", from_lang, to_lang);
                RefineOutcome {
                    output: cleaned,
                    note: Some(format!("ИИ-доработка: {}", config.model.trim())),
                }
            }
        }
        Err(e) => {
            warn!("ИИ-доработка не удалась: {}", e);
            RefineOutcome {
                output: output.to_string(),
                note: Some(format!("ИИ-доработка не удалась: {e}")),
            }
        }
    }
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
        assert_eq!(parse_chat_response(body, false).unwrap(), "pong");
    }

    #[test]
    fn parses_anthropic_response() {
        let body =
            r#"{"content":[{"type":"thinking","thinking":"..."},{"type":"text","text":"pong"}]}"#;
        assert_eq!(parse_chat_response(body, true).unwrap(), "pong");
    }

    #[test]
    fn parses_api_error() {
        let body = r#"{"error":{"message":"invalid api key"}}"#;
        let err = parse_chat_response(body, false).unwrap_err();
        assert!(err.contains("invalid api key"));
    }
}
