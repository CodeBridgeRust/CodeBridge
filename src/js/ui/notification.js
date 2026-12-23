// Модуль всплывающих уведомлений и подтверждения
//
// Заменяет нативные alert()/confirm(): в Tauri-WebView они могут вешать
// и ронять окно, поэтому все сообщения показываются внутри приложения.
// Уведомления — неблокирующие тосты в правом нижнем углу; подтверждения
// — модальное окно с возвратом Promise<boolean>.

const ICONS = {
    error:
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"></circle><line x1="15" y1="9" x2="9" y2="15"></line><line x1="9" y1="9" x2="15" y2="15"></line></svg>',
    success:
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 11.08V12a10 10 0 1 1-5.93-9.14"></path><polyline points="22 4 12 14.01 9 11.01"></polyline></svg>',
    warning:
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"></path><line x1="12" y1="9" x2="12" y2="13"></line><line x1="12" y1="17" x2="12.01" y2="17"></line></svg>',
    info:
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"></circle><line x1="12" y1="16" x2="12" y2="12"></line><line x1="12" y1="8" x2="12.01" y2="8"></line></svg>',
    close:
        '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>',
};

let container = null;

function ensureContainer() {
    if (container && container.isConnected) return container;
    container = document.createElement('div');
    container.id = 'notificationContainer';
    container.className = 'notification-container';
    document.body.appendChild(container);
    return container;
}

/**
 * Показать уведомление.
 * @param {string} message - текст сообщения
 * @param {object} [options]
 * @param {string} [options.type] - 'info' | 'success' | 'warning' | 'error'
 * @param {string} [options.title] - заголовок (опционально)
 * @param {number} [options.duration] - время автоскрытия в мс (0 — не скрывать)
 * @returns {Function} функция ручного закрытия
 */
export function showNotification(message, options = {}) {
    const { type = 'info', title = '', duration = type === 'error' ? 10000 : 5000 } = options;
    const host = ensureContainer();

    const element = document.createElement('div');
    element.className = `notification notification-${type}`;
    element.setAttribute('role', type === 'error' ? 'alert' : 'status');

    const icon = document.createElement('span');
    icon.className = 'notification-icon';
    icon.innerHTML = ICONS[type] || ICONS.info;

    const content = document.createElement('div');
    content.className = 'notification-content';

    if (title) {
        const titleEl = document.createElement('div');
        titleEl.className = 'notification-title';
        titleEl.textContent = title;
        content.appendChild(titleEl);
    }

    const messageEl = document.createElement('div');
    messageEl.className = 'notification-message';
    messageEl.textContent = message == null ? '' : String(message);
    content.appendChild(messageEl);

    const closeBtn = document.createElement('button');
    closeBtn.className = 'notification-close';
    closeBtn.type = 'button';
    closeBtn.title = 'Закрыть';
    closeBtn.innerHTML = ICONS.close;
    closeBtn.addEventListener('click', () => dismiss());

    element.append(icon, content, closeBtn);
    host.appendChild(element);

    // Анимация появления
    requestAnimationFrame(() => element.classList.add('notification-visible'));

    let timer = 0;
    let closed = false;

    function dismiss() {
        if (closed) return;
        closed = true;
        window.clearTimeout(timer);
        element.classList.remove('notification-visible');
        window.setTimeout(() => element.remove(), 300);
    }

    if (duration > 0) {
        timer = window.setTimeout(dismiss, duration);
        // Наведение останавливает автоскрытие, уход — даёт ещё 2 секунды
        element.addEventListener('mouseenter', () => window.clearTimeout(timer));
        element.addEventListener('mouseleave', () => {
            if (!closed) timer = window.setTimeout(dismiss, 2000);
        });
    }

    return dismiss;
}

export function showInfo(message, title = 'CodeBridge') {
    return showNotification(message, { type: 'info', title });
}

export function showSuccess(message, title = 'Готово') {
    return showNotification(message, { type: 'success', title });
}

export function showWarning(message, title = 'Внимание') {
    return showNotification(message, { type: 'warning', title });
}

export function showError(message, title = 'Ошибка') {
    return showNotification(message, { type: 'error', title });
}

/**
 * Модальное подтверждение — замена нативному confirm().
 * @param {object} [options]
 * @param {string} [options.title] - заголовок окна
 * @param {string} [options.message] - текст вопроса
 * @param {string} [options.confirmLabel] - подпись кнопки подтверждения
 * @param {string} [options.cancelLabel] - подпись кнопки отмены
 * @returns {Promise<boolean>} true — подтверждено, false — отменено
 */
export function confirmPopup(options = {}) {
    const {
        title = 'Подтверждение',
        message = '',
        confirmLabel = 'OK',
        cancelLabel = 'Отмена',
    } = options;

    return new Promise((resolve) => {
        const overlay = document.createElement('div');
        overlay.className = 'confirm-overlay';

        const card = document.createElement('div');
        card.className = 'confirm-modal';
        card.setAttribute('role', 'alertdialog');
        card.setAttribute('aria-modal', 'true');

        const titleEl = document.createElement('h3');
        titleEl.className = 'confirm-title';
        titleEl.textContent = title;

        const messageEl = document.createElement('p');
        messageEl.className = 'confirm-message';
        messageEl.textContent = message;

        const actions = document.createElement('div');
        actions.className = 'confirm-actions';

        const cancelBtn = document.createElement('button');
        cancelBtn.className = 'jb-button jb-button-secondary';
        cancelBtn.type = 'button';
        cancelBtn.textContent = cancelLabel;

        const confirmBtn = document.createElement('button');
        confirmBtn.className = 'jb-button jb-button-primary';
        confirmBtn.type = 'button';
        confirmBtn.textContent = confirmLabel;

        actions.append(cancelBtn, confirmBtn);
        card.append(titleEl, messageEl, actions);
        overlay.appendChild(card);

        let closed = false;

        function close(result) {
            if (closed) return;
            closed = true;
            document.removeEventListener('keydown', onKeydown);
            overlay.classList.remove('confirm-visible');
            window.setTimeout(() => overlay.remove(), 300);
            resolve(result);
        }

        function onKeydown(e) {
            if (e.key === 'Escape') {
                e.preventDefault();
                close(false);
            }
        }

        cancelBtn.addEventListener('click', () => close(false));
        confirmBtn.addEventListener('click', () => close(true));
        overlay.addEventListener('click', (e) => {
            if (e.target === overlay) close(false);
        });
        document.addEventListener('keydown', onKeydown);

        document.body.appendChild(overlay);
        requestAnimationFrame(() => overlay.classList.add('confirm-visible'));
        confirmBtn.focus();
    });
}