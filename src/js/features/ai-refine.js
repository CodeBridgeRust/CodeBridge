// Модуль ИИ-оптимизации результата транспиляции
//
// Кнопка «Оптимизировать с ИИ» появляется рядом с «Перевести» только когда
// ИИ включён в настройках. Сам перевод по-прежнему чисто алгоритмический.
// Во время оптимизации показывается всплывающее окно с цепочкой рассуждений
// модели: его можно свернуть/развернуть, скрыть и вернуть.

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

import { showError, showWarning } from '../ui/notification.js';
import { wrapCodeArea } from '../editor/code-area.js';

// Событие, которое settings-modal рассылает после сохранения конфига ИИ
const SETTINGS_CHANGED_EVENT = 'codebridge:llm-settings-changed';

let refineBtn;
let panel;
let panelBody;
let panelText;
let panelStatus;
let toggleBtn;
let closeBtn;
let reopenBtn;

let isRefining = false;

export function initAiRefine() {
    refineBtn = document.getElementById('aiRefineBtn');
    panel = document.getElementById('aiReasoningPanel');
    panelBody = document.getElementById('aiReasoningBody');
    panelText = document.getElementById('aiReasoningText');
    panelStatus = document.getElementById('aiReasoningStatus');
    toggleBtn = document.getElementById('aiReasoningToggle');
    closeBtn = document.getElementById('aiReasoningClose');
    reopenBtn = document.getElementById('aiReasoningReopen');

    if (!refineBtn || !panel) {
        console.warn('AI refine elements not found');
        return;
    }

    refineBtn.addEventListener('click', runRefine);

    if (toggleBtn) {
        toggleBtn.addEventListener('click', () => {
            panel.classList.toggle('ai-reasoning-collapsed');
        });
    }

    if (closeBtn) {
        closeBtn.addEventListener('click', () => {
            panel.hidden = true;
            if (reopenBtn) reopenBtn.hidden = false;
        });
    }

    if (reopenBtn) {
        reopenBtn.addEventListener('click', () => {
            reopenBtn.hidden = true;
            panel.hidden = false;
            panel.classList.remove('ai-reasoning-collapsed');
        });
    }

    // Дельты цепочки рассуждений из Rust
    listen('llm-reasoning', (event) => {
        appendReasoning(event.payload);
    });

    // Видимость кнопки следует за настройками ИИ
    window.addEventListener(SETTINGS_CHANGED_EVENT, refreshVisibility);
    refreshVisibility();
}

// Показывать кнопку только при включённом ИИ
export async function refreshVisibility() {
    if (!refineBtn) return;
    try {
        const config = await invoke('llm_get_config');
        const visible = Boolean(config && config.enabled);
        refineBtn.style.display = visible ? '' : 'none';
        if (!visible) {
            // Кнопку скрыли — убираем и окно рассуждений
            panel.hidden = true;
            if (reopenBtn) reopenBtn.hidden = true;
        }
    } catch (error) {
        console.warn('Не удалось получить конфиг ИИ:', error);
        refineBtn.style.display = 'none';
    }
}

function setPanelStatus(text, isError = false) {
    if (!panelStatus) return;
    panelStatus.textContent = text || '';
    panelStatus.classList.toggle('ai-reasoning-error', isError);
}

function openPanelForRun() {
    if (!panel) return;
    panel.hidden = false;
    panel.classList.remove('ai-reasoning-collapsed');
    if (reopenBtn) reopenBtn.hidden = true;
    if (panelText) panelText.textContent = '';
    setPanelStatus('Модель думает…');
}

function appendReasoning(delta) {
    if (!panelText || !delta) return;
    panelText.textContent += delta;
    // Автопрокрутка к хвосту рассуждения
    const body = panelBody;
    if (body) body.scrollTop = body.scrollHeight;
}

function setBusy(busy) {
    isRefining = busy;
    if (!refineBtn) return;
    refineBtn.style.opacity = busy ? '0.7' : '1';
    refineBtn.style.pointerEvents = busy ? 'none' : 'auto';
}

async function runRefine() {
    if (isRefining) return;

    const source = wrapCodeArea(document.getElementById('inputCode'))?.value ?? '';
    const output = wrapCodeArea(document.getElementById('outputCode'))?.value ?? '';
    const fromLang = document.getElementById('input-lang-select')?.value ?? 'c';
    const toLang = document.getElementById('output-lang-select')?.value ?? 'python';

    if (!source.trim()) {
        showWarning('Сначала вставьте исходный код');
        return;
    }
    if (!output.trim()) {
        showWarning('Сначала выполните перевод — оптимизировать нечего');
        return;
    }

    openPanelForRun();
    setBusy(true);

    try {
        const result = await invoke('llm_refine', {
            source,
            fromLang,
            toLang,
            output,
        });

        // Финальная цепочка рассуждений (дельты уже показаны в реальном времени)
        if (result.reasoning && !panelText.textContent.trim()) {
            panelText.textContent = result.reasoning;
        }

        if (result.applied) {
            wrapCodeArea(document.getElementById('outputCode')).value = result.output;
            // Перерисовка подсветки — общий модуль редактора
            import('../editor/syntax-highlight.js').then(({ updateSyntaxHighlighting }) => {
                updateSyntaxHighlighting();
            });
            setPanelStatus('Готово — результат применён');
        } else {
            setPanelStatus('Готово — изменений нет');
        }
    } catch (error) {
        const message = typeof error === 'string' ? error : String(error);
        console.error('ИИ-оптимизация не удалась:', error);
        setPanelStatus('Ошибка', true);
        showError('ИИ-оптимизация не удалась: ' + message, 'Ответ ИИ недоступен');
    } finally {
        setBusy(false);
    }
}