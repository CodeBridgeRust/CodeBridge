@echo off
setlocal enabledelayedexpansion

echo Запуск Python сервиса...
docker run -d --name python-service -p 5002:5002 --restart unless-stopped python-service:latest

echo Запуск C service...
docker run -d --name c-service -p 5003:5003 --restart unless-stopped c-service:latest

echo Запуск Rust service...
docker run -d --name rust-service -p 5004:5004 --restart unless-stopped rust-service:latest

echo Сервисы запущены:
docker ps | findstr /R "python-service c-service rust-service"

echo.
echo Для остановки:
echo   docker stop python-service c-service rust-service
echo Для удаления:
echo   docker rm python-service c-service rust-service