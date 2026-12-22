#!/bin/bash

# Запуск Python сервиса в фоне
echo "Запуск Python сервиса..."
docker run -d \
  --name python-service \
  -p 5002:5002 \
  --restart unless-stopped \
  python-service:latest

# Запуск C service (для запуска C кода) в фоне
echo "Запуск C service..."
docker run -d \
  --name c-service \
  -p 5003:5003 \
  --restart unless-stopped \
  c-service:latest

# Запуск Rust service (rustc + запуск Rust кода) в фоне
echo "Запуск Rust service..."
docker run -d \
  --name rust-service \
  -p 5004:5004 \
  --restart unless-stopped \
  rust-service:latest

echo "Сервисы запущены:"
docker ps | grep -E "python-service|c-service|rust-service"

echo "
Для остановки:
  docker stop python-service c-service rust-service
Для удаления:
  docker rm python-service c-service rust-service
"