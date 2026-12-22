FROM python:3.11-slim

# Устанавливаем rustc (компилятор Rust) через rustup, minimal-профиль.
# build-essential (cc/gcc) нужен как linker для rustc.
RUN apt-get update && apt-get install -y --no-install-recommends \
    curl \
    ca-certificates \
    build-essential \
    && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:$PATH

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --profile minimal --default-toolchain stable --no-modify-path \
    && rustc --version

WORKDIR /app

# Копируем зависимости
COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt

# Копируем код сервиса
COPY . .

# Создаем пользователя для безопасности
RUN useradd -m -u 1000 parser && chown -R parser:parser /app
USER parser

# Запускаем сервис
EXPOSE 5004
CMD ["python", "app.py"]