// Модуль модального окна настроек

const THEME_KEY = 'illegacy-theme';

import { showError, confirmPopup } from '../ui/notification.js';
const UI_STYLE_KEY = 'illegacy-ui-style';
const COMPACT_MODE_KEY = 'illegacy-compact-mode';
const FONT_SIZE_KEY = 'illegacy-font-size';
const TAB_SIZE_KEY = 'illegacy-tab-size';

let modalOverlay;
let settingsModal;

function openSettings() {
    if (!modalOverlay) return;
    modalOverlay.classList.add('active');
    document.body.style.overflow = 'hidden';

    // Проверяем статус Docker при открытии.
    // checkDockerStatusInModal уже обновляет и бейдж, и индикаторы
    // обоих сервисов — второй одинаковый запрос не нужен.
    checkDockerStatusInModal();
}

function closeSettings() {
    if (!modalOverlay) return;
    modalOverlay.classList.remove('active');
    document.body.style.overflow = '';
}

export function initSettingsModal() {
    // Получаем элементы модального окна
    modalOverlay = document.getElementById('settingsModalOverlay');
    settingsModal = modalOverlay?.querySelector('.settings-modal');

    if (!modalOverlay || !settingsModal) {
        console.warn('Settings modal elements not found');
        return;
    }

    // Кнопки управления
    const openSettingsBtn = document.getElementById('openSettings');
    const closeSettingsBtn = document.getElementById('closeSettings');
    const cancelSettingsBtn = document.getElementById('cancelSettings');
    const saveSettingsBtn = document.getElementById('saveSettings');
    const resetSettingsBtn = document.getElementById('resetSettings');

    // Кнопка переустановки зависимостей
    const refreshDependenciesBtn = document.getElementById('refresh-dependencies-btn');

    // Открытие модального окна
    if (openSettingsBtn) {
        openSettingsBtn.addEventListener('click', openSettings);
    }

    // Закрытие модального окна
    if (closeSettingsBtn) {
        closeSettingsBtn.addEventListener('click', closeSettings);
    }

    if (cancelSettingsBtn) {
        cancelSettingsBtn.addEventListener('click', closeSettings);
    }

    // Закрытие по клику на overlay
    modalOverlay.addEventListener('click', (e) => {
        if (e.target === modalOverlay) {
            closeSettings();
        }
    });

    // Закрытие по Escape
    document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape' && modalOverlay.classList.contains('active')) {
            closeSettings();
        }
    });

    // Сохранение настроек
    if (saveSettingsBtn) {
        saveSettingsBtn.addEventListener('click', saveSettings);
    }

    // Сброс настроек
    if (resetSettingsBtn) {
        resetSettingsBtn.addEventListener('click', resetSettings);
    }

    // Обработчик кнопки переустановки зависимостей
    if (refreshDependenciesBtn) {
        refreshDependenciesBtn.addEventListener('click', handleRefreshDependencies);
    }

    // Кнопки операций над отдельными сервисами (скачать / удалить / переустановить)
    document.querySelectorAll('[data-service-action]').forEach((button) => {
        button.addEventListener('click', handleServiceAction);
    });

    // Инициализация настроек
    initSettingsValues();

    // Инициализация настроек ИИ
    initLlmSettings();

    // Навигация через табы
    setupTabs();

    console.log('Settings modal initialized');
}

async function saveSettings(e) {
    if (e) e.preventDefault();

    // Сохраняем тему в localStorage (тема уже применена в реальном времени)
    const themeSelect = document.getElementById('theme-select');
    if (themeSelect) {
        localStorage.setItem(THEME_KEY, themeSelect.value);
    }

    // Сохраняем стиль интерфейса (уже применён)
    const uiStyleSelect = document.getElementById('ui-style-select');
    if (uiStyleSelect) {
        localStorage.setItem(UI_STYLE_KEY, uiStyleSelect.value);
    }

    // Сохраняем компактный режим в localStorage (уже применён)
    const compactModeToggle = document.getElementById('compact-mode');
    if (compactModeToggle) {
        localStorage.setItem(COMPACT_MODE_KEY, compactModeToggle.checked.toString());
    }

    // Сохраняем размер шрифта
    const fontSizeSelect = document.getElementById('font-size-select');
    if (fontSizeSelect) {
        localStorage.setItem(FONT_SIZE_KEY, fontSizeSelect.value);
        applyFontSize(parseInt(fontSizeSelect.value, 10));
    }

    // Сохраняем размер табуляции
    const tabSizeSelect = document.getElementById('tab-size-select');
    if (tabSizeSelect) {
        localStorage.setItem(TAB_SIZE_KEY, tabSizeSelect.value);
        applyTabSize(parseInt(tabSizeSelect.value, 10));
    }

    // Сохраняем настройки ИИ (в каталоге конфигурации приложения)
    try {
        const { invoke } = window.__TAURI__.core;
        await invoke('llm_save_config', { config: collectLlmConfig() });
        // Даём знать модулю ИИ-оптимизации, чтобы обновить видимость кнопки
        window.dispatchEvent(new CustomEvent('illegacy:llm-settings-changed'));
    } catch (error) {
        console.error('Ошибка сохранения настроек ИИ:', error);
        showError('Не удалось сохранить настройки ИИ: ' + error);
    }

    closeSettings();
}

async function resetSettings(e) {
    if (e) e.preventDefault();
    
    const confirmed = await confirmPopup({
        title: 'Сброс настроек',
        message: 'Вы уверены, что хотите сбросить все настройки?',
        confirmLabel: 'Сбросить',
        cancelLabel: 'Отмена',
    });

    if (confirmed) {
        localStorage.removeItem(THEME_KEY);
        localStorage.removeItem(UI_STYLE_KEY);
        localStorage.removeItem(COMPACT_MODE_KEY);
        localStorage.removeItem(FONT_SIZE_KEY);
        localStorage.removeItem(TAB_SIZE_KEY);

        // Сбрасываем и настройки ИИ
        try {
            const { invoke } = window.__TAURI__.core;
            await invoke('llm_save_config', { config: defaultLlmConfig() });
        } catch (error) {
            console.error('Ошибка сброса настроек ИИ:', error);
        }
        
        // Перезагружаем страницу для применения настроек по умолчанию
        window.location.reload();
    }
}

function initSettingsValues() {
    // Тема
    const themeSelect = document.getElementById('theme-select');
    if (themeSelect) {
        const savedTheme = localStorage.getItem(THEME_KEY) || 'dark';
        themeSelect.value = savedTheme;
        // Применяем тему сразу при инициализации
        applyTheme(savedTheme);
        // Добавляем live-применение темы при изменении
        themeSelect.addEventListener('change', function(e) {
            applyTheme(e.target.value);
        });
    }

    // Стиль интерфейса (глассморфизм / необрутализм)
    const uiStyleSelect = document.getElementById('ui-style-select');
    if (uiStyleSelect) {
        const savedUiStyle = localStorage.getItem(UI_STYLE_KEY) || 'glass';
        uiStyleSelect.value = savedUiStyle;
        // Применяем стиль сразу при инициализации
        applyUiStyle(savedUiStyle);
        // Добавляем live-применение стиля при изменении
        uiStyleSelect.addEventListener('change', function(e) {
            applyUiStyle(e.target.value);
        });
    }

    // Компактный режим
    const compactModeToggle = document.getElementById('compact-mode');
    if (compactModeToggle) {
        const compactMode = localStorage.getItem(COMPACT_MODE_KEY) === 'true';
        compactModeToggle.checked = compactMode;
        // Применяем компактный режим сразу
        applyCompactMode(compactMode);
        // Добавляем live-применение при изменении
        compactModeToggle.addEventListener('change', function(e) {
            applyCompactMode(e.target.checked);
        });
    }

    // Размер шрифта
    const fontSizeSelect = document.getElementById('font-size-select');
    if (fontSizeSelect) {
        const savedFontSize = localStorage.getItem(FONT_SIZE_KEY) || '14';
        fontSizeSelect.value = savedFontSize;
        // Добавляем live-применение при изменении
        fontSizeSelect.addEventListener('change', function(e) {
            applyFontSize(parseInt(e.target.value, 10));
        });
    }

    // Размер табуляции
    const tabSizeSelect = document.getElementById('tab-size-select');
    if (tabSizeSelect) {
        const savedTabSize = localStorage.getItem(TAB_SIZE_KEY) || '4';
        tabSizeSelect.value = savedTabSize;
    }
}

function applyTheme(theme) {
    const html = document.documentElement;
    
    if (theme === 'auto') {
        const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
        html.setAttribute('data-bs-theme', prefersDark ? 'dark' : 'light');
    } else {
        html.setAttribute('data-bs-theme', theme);
    }
}

function applyUiStyle(style) {
    const html = document.documentElement;

    if (style === 'neubrutalism') {
        html.setAttribute('data-ui-style', 'neubrutalism');
    } else {
        html.removeAttribute('data-ui-style');
    }
}

function applyCompactMode(enabled) {
    document.documentElement.setAttribute('data-compact-mode', enabled.toString());
}

function applyFontSize(size) {
    // Импортируем функцию applyFontSize из модуля zoom
    import('../editor/zoom.js').then(({ applyFontSize: applyZoomFontSize }) => {
        applyZoomFontSize(size);
    });
}

function applyTabSize(size) {
    const event = new CustomEvent('settings-change', {
        detail: { type: 'tab-size', value: size }
    });
    document.dispatchEvent(event);
}

function setupTabs() {
    const tabs = document.querySelectorAll('.settings-tab');
    const sections = document.querySelectorAll('.settings-section');
    
    tabs.forEach(tab => {
        tab.addEventListener('click', function() {
            const targetTab = this.dataset.tab;
            
            // Удаляем активный класс у всех табов и секций
            tabs.forEach(t => t.classList.remove('active'));
            sections.forEach(s => s.classList.remove('active'));
            
            // Добавляем активный класс текущему табу и секции
            this.classList.add('active');
            const targetSection = document.getElementById(targetTab);
            if (targetSection) {
                targetSection.classList.add('active');
            }
        });
    });
}

async function checkDockerStatusInModal() {
    const dockerStatusEl = document.getElementById('docker-status');
    if (!dockerStatusEl) return;

    try {
        const { invoke } = window.__TAURI__.core;

        // Используем новую команду для проверки всех сервисов
        const servicesStatus = await invoke('check_docker_services_status');

        const allReady = servicesStatus.python_service && 
                         servicesStatus.c_service && 
                         servicesStatus.rust_service;
        const partialReady = servicesStatus.python_service || 
                             servicesStatus.c_service || 
                             servicesStatus.rust_service;

        if (allReady) {
            dockerStatusEl.className = 'badge badge-success';
            dockerStatusEl.textContent = 'Готов';
        } else if (partialReady) {
            dockerStatusEl.className = 'badge badge-warning';
            dockerStatusEl.textContent = 'Частично';
        } else {
            dockerStatusEl.className = 'badge badge-error';
            dockerStatusEl.textContent = 'Не готов';
        }

        // Обновляем индикаторы сервисов
        updateServiceStatusUI(servicesStatus);

    } catch (error) {
        console.error('Ошибка при проверке сервисов:', error);
        dockerStatusEl.className = 'badge badge-error';
        dockerStatusEl.textContent = 'Ошибка';
    }
}

// Проверка статусов всех сервисов
async function checkAllServicesStatusInModal() {
    try {
        const { invoke } = window.__TAURI__.core;
        const servicesStatus = await invoke('check_docker_services_status');
        updateServiceStatusUI(servicesStatus);
    } catch (error) {
        console.error('Ошибка при проверке сервисов:', error);
    }
}

// Обновление UI индикаторов сервисов
function updateServiceStatusUI(status) {
    // Python Service
    const pythonDot = document.getElementById('python-service-dot');
    const pythonLabel = document.getElementById('python-service-label');
    if (pythonDot && pythonLabel) {
        updateServiceIndicator(pythonDot, pythonLabel, status.python_service);
    }

    // C Service
    const cServiceDot = document.getElementById('c-service-dot');
    const cServiceLabel = document.getElementById('c-service-label');
    if (cServiceDot && cServiceLabel) {
        updateServiceIndicator(cServiceDot, cServiceLabel, status.c_service);
    }

    // Rust Service
    const rustServiceDot = document.getElementById('rust-service-dot');
    const rustServiceLabel = document.getElementById('rust-service-label');
    if (rustServiceDot && rustServiceLabel) {
        updateServiceIndicator(rustServiceDot, rustServiceLabel, status.rust_service);
    }
}

// Обновление одного индикатора сервиса
function updateServiceIndicator(dot, label, isReady) {
    dot.classList.remove('ready', 'pending', 'error');
    if (isReady) {
        dot.classList.add('ready');
        label.textContent = 'Готов';
        label.style.color = 'var(--success)';
    } else {
        dot.classList.add('error');
        label.textContent = 'Не готов';
        label.style.color = 'var(--error)';
    }
}

// Обработчик кнопки переустановки зависимостей
async function handleRefreshDependencies() {
    const { startRefreshProcess } = await import('./progress-modal.js');
    await startRefreshProcess();
}

// Обработчик операции над отдельным сервисом
// (data-service: python | c | rust, data-service-action: download | remove | reinstall)
async function handleServiceAction(e) {
    const button = e.currentTarget;
    const { startServiceAction } = await import('./progress-modal.js');
    await startServiceAction(button.dataset.service, button.dataset.serviceAction);
}

// ---------------------------------------------------------------------------
// Настройки ИИ по API
// ---------------------------------------------------------------------------

// Плейсхолдеры полей для стандартных провайдеров
const LLM_PLACEHOLDERS = {
    openai: {
        url: 'https://api.openai.com/v1',
        model: 'например gpt-4o-mini',
    },
    anthropic: {
        url: 'https://api.anthropic.com',
        model: 'например claude-sonnet-4-5',
    },
};

const LLM_REASONING_LEVELS = ['off', 'low', 'medium', 'high'];

function defaultLlmConfig() {
    return {
        enabled: false,
        provider: 'openai',
        base_url: '',
        api_key: '',
        model: '',
        reasoning: 'medium',
        vision: false,
    };
}

function collectLlmConfig() {
    return {
        enabled: document.getElementById('llm-enabled').checked,
        provider: document.getElementById('llm-provider').value,
        base_url: document.getElementById('llm-base-url').value.trim(),
        api_key: document.getElementById('llm-api-key').value.trim(),
        model: document.getElementById('llm-model').value.trim(),
        reasoning: document.getElementById('llm-reasoning').value,
        vision: document.getElementById('llm-vision').checked,
    };
}

function applyLlmConfig(config) {
    document.getElementById('llm-enabled').checked = !!config.enabled;
    document.getElementById('llm-provider').value =
        config.provider === 'anthropic' ? 'anthropic' : 'openai';
    document.getElementById('llm-base-url').value = config.base_url || '';
    document.getElementById('llm-api-key').value = config.api_key || '';
    document.getElementById('llm-model').value = config.model || '';
    document.getElementById('llm-reasoning').value = LLM_REASONING_LEVELS.includes(config.reasoning)
        ? config.reasoning
        : 'medium';
    document.getElementById('llm-vision').checked = !!config.vision;
    updateLlmGroupVisibility();
    updateLlmPlaceholders();
}

function updateLlmGroupVisibility() {
    const group = document.getElementById('llm-settings-group');
    const toggle = document.getElementById('llm-enabled');
    if (group && toggle) {
        group.style.display = toggle.checked ? '' : 'none';
    }
}

function updateLlmPlaceholders() {
    const provider = document.getElementById('llm-provider').value;
    const placeholders = LLM_PLACEHOLDERS[provider] || LLM_PLACEHOLDERS.openai;
    document.getElementById('llm-base-url').placeholder = placeholders.url;
    document.getElementById('llm-model').placeholder = placeholders.model;
}

function setLlmStatusBadge(className, text, title) {
    const badge = document.getElementById('llm-status');
    if (!badge) return;
    badge.className = 'badge ' + className;
    badge.textContent = text;
    if (title !== undefined) badge.title = title;
}

async function loadLlmSettings() {
    if (!document.getElementById('llm-settings-group')) return;

    updateLlmGroupVisibility();
    updateLlmPlaceholders();

    try {
        const { invoke } = window.__TAURI__.core;
        const config = await invoke('llm_get_config');
        applyLlmConfig(config);
    } catch (error) {
        console.error('Ошибка загрузки настроек ИИ:', error);
    }
}

async function checkLlmConnection() {
    const button = document.getElementById('llm-check-btn');
    button.disabled = true;
    setLlmStatusBadge('badge-secondary', 'Проверка...', 'Отправка тестового запроса');

    try {
        const { invoke } = window.__TAURI__.core;
        const result = await invoke('llm_check_connection', { config: collectLlmConfig() });

        if (result.ok) {
            setLlmStatusBadge('badge-success', 'Подключено', result.message);
        } else {
            setLlmStatusBadge('badge-error', 'Ошибка', result.message);
        }
        console.log('Проверка подключения к ИИ:', result);
    } catch (error) {
        console.error('Ошибка проверки подключения к ИИ:', error);
        setLlmStatusBadge('badge-error', 'Ошибка', String(error));
    } finally {
        button.disabled = false;
    }
}

function initLlmSettings() {
    if (!document.getElementById('llm-settings-group')) return;

    const enabledToggle = document.getElementById('llm-enabled');
    if (enabledToggle) {
        enabledToggle.addEventListener('change', updateLlmGroupVisibility);
    }

    const providerSelect = document.getElementById('llm-provider');
    if (providerSelect) {
        providerSelect.addEventListener('change', updateLlmPlaceholders);
    }

    const checkButton = document.getElementById('llm-check-btn');
    if (checkButton) {
        checkButton.addEventListener('click', checkLlmConnection);
    }

    loadLlmSettings();
}

// Экспортируем функцию для обновления статусов после переустановки
export async function refreshDockerServicesStatus() {
    await checkAllServicesStatusInModal();
}
