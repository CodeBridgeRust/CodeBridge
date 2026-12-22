#!/usr/bin/env python3

from flask import Flask, request, jsonify
import re
import subprocess
import tempfile
import os
import signal

app = Flask(__name__)

# Глобальная переменная для хранения текущего процесса
current_process = None


# Объявление точки входа генератора: `extern "C" fn main`, возможно уже
# с модификаторами видимости (`pub`, `pub(crate)`) и `unsafe`.
MAIN_FN_RE = re.compile(
    r'(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?extern "C" fn main\b'
)


def wrap_rust_source(code):
    """
    Готовит исходник Rust к компиляции.

    Транспилятор C -> Rust выдаёт `extern "C" fn main() -> i32`,
    которая не совпадает с точкой входа rustc, поэтому такой код
    оборачивается в модуль, а настоящая точка входа объявляет обёртка
    (то же самое делает tests/raw_c_to_rust.rs). Код, в котором уже
    есть обычная `fn main`, компилируется как есть.

    Args:
        code: Rust код для выполнения

    Returns:
        str: исходник, пригодный для компиляции
    """
    if 'extern "C" fn main' in code:
        # Внутри модуля точка входа должна быть публичной: если
        # сгенерированный main объявлен без pub — открываем видимость.
        # Генератор выдаёт `pub unsafe extern "C" fn main`, так что
        # `pub` уже может присутствовать — добавлять его повторно
        # нельзя (иначе `pub unsafe pub extern ...`).
        match = MAIN_FN_RE.search(code)
        if match and not match.group(0).startswith('pub'):
            code = (
                code[: match.start()]
                + 'pub '
                + match.group(0)
                + code[match.end() :]
            )
        return (
            "mod generated {\n"
            + code
            + "\n}\n\n"
            + "fn main() {\n"
            + "    unsafe {\n"
            + "        generated::main();\n"
            + "    }\n"
            + "}\n"
        )
    return code


def execute_rust_code(code):
    """
    Выполняет Rust код (компилирует rustc и запускает) и возвращает результат.

    Args:
        code: Rust код для выполнения

    Returns:
        tuple: (stdout, stderr, return_code)
    """
    global current_process

    try:
        # Создаем временную директорию
        temp_dir = tempfile.mkdtemp()
        src_file = os.path.join(temp_dir, 'program.rs')
        executable = os.path.join(temp_dir, 'program')

        # Записываем Rust код во временный файл
        with open(src_file, 'w', newline='\n') as f:
            f.write(wrap_rust_source(code))

        # Шаг 1: Компилируем код с помощью rustc
        compile_result = subprocess.run(
            ['rustc', '--edition', '2021', '-o', executable, src_file],
            capture_output=True,
            text=True,
            timeout=60
        )

        if compile_result.returncode != 0:
            # Ошибка компиляции
            try:
                for filename in os.listdir(temp_dir):
                    filepath = os.path.join(temp_dir, filename)
                    if os.path.isfile(filepath):
                        os.unlink(filepath)
                os.rmdir(temp_dir)
            except:
                pass
            return "", f"Ошибка компиляции:\n{compile_result.stderr}", -1

        # Шаг 2: Запускаем скомпилированную программу
        current_process = subprocess.Popen(
            [executable],
            cwd=temp_dir,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            preexec_fn=os.setsid if os.name != 'nt' else None
        )

        stdout, stderr = current_process.communicate(timeout=30)
        return_code = current_process.returncode

        # Очищаем процесс
        current_process = None

        # Очищаем временные файлы
        try:
            for filename in os.listdir(temp_dir):
                filepath = os.path.join(temp_dir, filename)
                try:
                    if os.path.isfile(filepath):
                        os.unlink(filepath)
                except:
                    pass
            os.rmdir(temp_dir)
        except:
            pass

        return stdout, stderr, return_code

    except subprocess.TimeoutExpired:
        if current_process:
            try:
                os.killpg(os.getpgid(current_process.pid), signal.SIGTERM)
            except:
                current_process.terminate()
        return "", "Выполнение превысило лимит времени (30 секунд)", -1
    except FileNotFoundError:
        return "", "rustc не найден в PATH", -1
    except Exception as e:
        return "", f"Ошибка выполнения: {str(e)}", -1
    finally:
        current_process = None


@app.route('/health', methods=['GET'])
def health():
    """Проверка здоровья сервиса"""
    try:
        rustc_result = subprocess.run(
            ['rustc', '--version'],
            capture_output=True,
            timeout=2
        )
        rustc_available = rustc_result.returncode == 0
    except:
        rustc_available = False

    return jsonify({
        "status": "ok",
        "service": "rust-service",
        "rustc_available": rustc_available
    })


@app.route('/execute', methods=['POST'])
def execute():
    """
    Выполняет Rust код (компилирует rustc и запускает).

    Ожидает JSON: {"code": "fn main() { println!(\"Hello\"); }"}

    Возвращает JSON: {
        "success": true,
        "stdout": "...",
        "stderr": "...",
        "return_code": 0
    }
    """
    try:
        data = request.get_json()
        if not data or 'code' not in data:
            return jsonify({"error": "No code provided"}), 400

        code = data['code']

        # Выполняем код
        stdout, stderr, return_code = execute_rust_code(code)

        success = return_code == 0

        return jsonify({
            "success": success,
            "stdout": stdout,
            "stderr": stderr,
            "return_code": return_code
        })

    except Exception as e:
        return jsonify({
            "success": False,
            "error": str(e)
        }), 500


@app.route('/stop', methods=['POST'])
def stop():
    """
    Останавливает текущий выполняемый процесс.

    Возвращает JSON: {
        "success": true,
        "message": "Process stopped"
    }
    """
    global current_process

    if current_process:
        try:
            os.killpg(os.getpgid(current_process.pid), signal.SIGTERM)
            current_process = None
            return jsonify({
                "success": True,
                "message": "Process stopped"
            })
        except Exception as e:
            return jsonify({
                "success": False,
                "error": str(e)
            }), 500
    else:
        return jsonify({
            "success": True,
            "message": "No running process"
        })


@app.route('/info', methods=['GET'])
def info():
    """Информация о сервисе"""
    try:
        version_result = subprocess.run(
            ['rustc', '--version'],
            capture_output=True,
            text=True,
            timeout=2
        )
        version = version_result.stdout.strip() if version_result.stdout else "Unknown"
    except:
        version = "Unknown"

    return jsonify({
        "description": "Rust code executor using rustc",
        "version": version,
        "timeout": "30 seconds (run) + 60 seconds (compile)"
    })


if __name__ == '__main__':
    app.run(host='0.0.0.0', port=5004, debug=False)