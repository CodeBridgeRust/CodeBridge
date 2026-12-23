// Модуль выполнения кода из панели результата (Python / Rust)

const { invoke } = window.__TAURI__.core;

import { showError, showWarning } from '../ui/notification.js';
import { wrapCodeArea } from '../editor/code-area.js';

let isOutputServiceRunning = false;

export function initPythonExecution() {
    const runOutputBtn = document.getElementById('runOutput');
    const stopOutputBtn = document.getElementById('stopOutput');
    const outputLangSelect = document.getElementById('output-lang-select');

    if (!runOutputBtn || !stopOutputBtn || !outputLangSelect) {
        console.warn('Python execution elements not found');
        return;
    }

    // Обработчик кнопки запуска (язык определяется селектом результата)
    runOutputBtn.addEventListener('click', async () => {
        if (outputLangSelect.value === 'rust') {
            await runRustCode();
        } else {
            await runPythonCode();
        }
    });

    // Обработчик кнопки остановки
    stopOutputBtn.addEventListener('click', async () => {
        if (outputLangSelect.value === 'rust') {
            await stopRustExecution();
        } else {
            await stopPythonExecution();
        }
    });

    // Проверка доступности сервиса при изменении языка
    outputLangSelect.addEventListener('change', () => {
        updatePythonButtonsState();
    });

    // Перепроверка доступности после операций над сервисами в настройках
    // (установка/удаление/переустановка), иначе состояние кэшируется
    // и кнопка запуска остаётся отключённой до перезапуска приложения
    window.addEventListener('codebridge:docker-services-changed', () => {
        updatePythonButtonsState();
    });

    // Начальная проверка
    updatePythonButtonsState();

    console.log('Python execution initialized');
}

async function checkPythonServiceAvailable() {
    try {
        const status = await invoke('check_python_status');
        return status.available && status.python_available;
    } catch (error) {
        console.error('Ошибка проверки Python сервиса:', error);
        return false;
    }
}

async function checkRustServiceAvailable() {
    try {
        const status = await invoke('check_rust_status');
        return status.available && status.rustc_available;
    } catch (error) {
        console.error('Ошибка проверки Rust сервиса:', error);
        return false;
    }
}

function updatePythonButtonsState() {
    const runOutputBtn = document.getElementById('runOutput');
    const stopOutputBtn = document.getElementById('stopOutput');
    const outputLangSelect = document.getElementById('output-lang-select');

    if (!runOutputBtn || !stopOutputBtn || !outputLangSelect) return;

    const selectedLang = outputLangSelect.value;

    // Кнопки активны только если выбран поддерживаемый язык и сервис доступен
    if (selectedLang === 'python' || selectedLang === 'rust') {
        // Для Rust проверяем доступность rust-сервиса, для Python — python-сервиса
        const checkPromise = selectedLang === 'rust'
            ? checkRustServiceAvailable()
            : checkPythonServiceAvailable();

        const serviceName = selectedLang === 'rust' ? 'Rust' : 'Python';

        // Проверяем доступность сервиса
        checkPromise.then(available => {
            isOutputServiceRunning = available;

            if (available) {
                runOutputBtn.disabled = false;
                runOutputBtn.title = `Запустить ${serviceName} код`;
                stopOutputBtn.disabled = false;
                stopOutputBtn.title = 'Остановить выполнение';
            } else {
                runOutputBtn.disabled = true;
                runOutputBtn.title = `${serviceName} сервис недоступен (требуется Docker)`;
                stopOutputBtn.disabled = true;
                stopOutputBtn.title = `${serviceName} сервис недоступен`;
            }
        });
    } else {
        // Для других языков кнопки пока отключены
        runOutputBtn.disabled = true;
        runOutputBtn.title = 'Запуск кода доступен только для Python и Rust';
        stopOutputBtn.disabled = true;
        stopOutputBtn.title = 'Остановка доступна только для Python и Rust';
    }
}

async function runPythonCode() {
    const outputCode = wrapCodeArea(document.getElementById('outputCode'));
    const runOutputBtn = document.getElementById('runOutput');
    const stopOutputBtn = document.getElementById('stopOutput');

    if (!outputCode || !runOutputBtn) return;

    const code = outputCode.value;

    if (!code || !code.trim()) {
        showWarning('Введите Python код для запуска');
        return;
    }

    // Блокируем кнопку запуска на время выполнения
    runOutputBtn.disabled = true;
    runOutputBtn.innerHTML = `
        <svg class="spinner" xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 12a9 9 0 1 1-6.219-8.56"></path>
        </svg>
    `;

    try {
        // Импортируем функцию для записи в терминал
        const { writeToOutputTerminal } = await import('../ui/terminal-panel.js');
        
        writeToOutputTerminal('Запуск выполнения Python кода...', 'info');

        const result = await invoke('execute_python_code', { code });

        if (result.success) {
            // Выводим stdout в терминал
            if (result.stdout) {
                writeToOutputTerminal(result.stdout, 'success');
            }
            
            // Выводим stderr в терминал (если есть)
            if (result.stderr) {
                writeToOutputTerminal(result.stderr, 'error');
            }

            writeToOutputTerminal(`Выполнение завершено (код возврата: ${result.return_code || 0})`, 'info');
        } else {
            writeToOutputTerminal(`Ошибка выполнения: ${result.stderr || 'Неизвестная ошибка'}`, 'error');
        }
    } catch (error) {
        const { writeToOutputTerminal } = await import('../ui/terminal-panel.js');
        writeToOutputTerminal(`Критическая ошибка: ${error}`, 'error');
        console.error('Ошибка выполнения Python кода:', error);
        showError('Ошибка при выполнении Python кода: ' + error);
    } finally {
        // Восстанавливаем кнопку запуска
        runOutputBtn.disabled = false;
        runOutputBtn.innerHTML = `
            <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="currentColor" stroke="none">
                <polygon points="5 3 19 12 5 21 5 3"></polygon>
            </svg>
        `;
    }
}

async function stopPythonExecution() {
    const runOutputBtn = document.getElementById('runOutput');
    const stopOutputBtn = document.getElementById('stopOutput');

    try {
        const { writeToOutputTerminal } = await import('../ui/terminal-panel.js');
        
        writeToOutputTerminal('Остановка выполнения...', 'warning');

        const message = await invoke('stop_python_execution');
        
        writeToOutputTerminal(message, 'info');
    } catch (error) {
        const { writeToOutputTerminal } = await import('../ui/terminal-panel.js');
        writeToOutputTerminal(`Ошибка остановки: ${error}`, 'error');
        console.error('Ошибка остановки Python:', error);
    }
}

async function runRustCode() {
    const outputCode = wrapCodeArea(document.getElementById('outputCode'));
    const runOutputBtn = document.getElementById('runOutput');
    const stopOutputBtn = document.getElementById('stopOutput');

    if (!outputCode || !runOutputBtn) return;

    const code = outputCode.value;

    if (!code || !code.trim()) {
        showWarning('Введите Rust код для запуска');
        return;
    }

    // Блокируем кнопку запуска на время выполнения
    runOutputBtn.disabled = true;
    runOutputBtn.innerHTML = `
        <svg class="spinner" xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 12a9 9 0 1 1-6.219-8.56"></path>
        </svg>
    `;

    try {
        // Импортируем функцию для записи в терминал
        const { writeToOutputTerminal } = await import('../ui/terminal-panel.js');

        writeToOutputTerminal('Запуск выполнения Rust кода (компиляция rustc + запуск)...', 'info');

        const result = await invoke('execute_rust_code', { code });

        if (result.success) {
            // Выводим stdout в терминал
            if (result.stdout) {
                writeToOutputTerminal(result.stdout, 'success');
            }

            // Выводим stderr в терминал (если есть)
            if (result.stderr) {
                writeToOutputTerminal(result.stderr, 'error');
            }

            writeToOutputTerminal(`Выполнение завершено (код возврата: ${result.return_code || 0})`, 'info');
        } else {
            writeToOutputTerminal(`Ошибка выполнения: ${result.stderr || 'Неизвестная ошибка'}`, 'error');
        }
    } catch (error) {
        const { writeToOutputTerminal } = await import('../ui/terminal-panel.js');
        writeToOutputTerminal(`Критическая ошибка: ${error}`, 'error');
        console.error('Ошибка выполнения Rust кода:', error);
        showError('Ошибка при выполнении Rust кода: ' + error);
    } finally {
        // Восстанавливаем кнопку запуска
        runOutputBtn.disabled = false;
        runOutputBtn.innerHTML = `
            <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="currentColor" stroke="none">
                <polygon points="5 3 19 12 5 21 5 21 5 3"></polygon>
            </svg>
        `;
    }
}

async function stopRustExecution() {
    try {
        const { writeToOutputTerminal } = await import('../ui/terminal-panel.js');

        writeToOutputTerminal('Остановка выполнения...', 'warning');

        const message = await invoke('stop_rust_execution');

        writeToOutputTerminal(message, 'info');
    } catch (error) {
        const { writeToOutputTerminal } = await import('../ui/terminal-panel.js');
        writeToOutputTerminal(`Ошибка остановки: ${error}`, 'error');
        console.error('Ошибка остановки Rust:', error);
    }
}

// Публичная функция для проверки доступности сервисов результата
export function isPythonAvailable() {
    return isOutputServiceRunning;
}
