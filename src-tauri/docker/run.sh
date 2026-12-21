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

echo "Сервисы запущены:"
docker ps | grep -E "python-service|c-service"

echo "
Для остановки:
  docker stop python-service c-service
Для удаления:
  docker rm python-service c-service
"