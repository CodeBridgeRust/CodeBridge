#!/bin/bash

set -e

echo "Сборка Docker образов для запуска кода..."

# Сборка Python сервиса
echo "Сборка python-service..."
cd python-service
docker build -t python-service:latest .
cd ..

# Сборка C service (для запуска C кода)
echo "Сборка c-service..."
cd c-service
docker build -t c-service:latest .
cd ..

# Сборка Rust service (компилятор rustc + запуск Rust кода)
echo "Сборка rust-service..."
cd rust-service
docker build -t rust-service:latest .
cd ..

echo "Готово! Образы собраны:"
docker images | grep -E "python-service|c-service|rust-service"