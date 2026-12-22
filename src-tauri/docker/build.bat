@echo off
setlocal enabledelayedexpansion

echo Сборка Docker образов для запуска кода...

echo Сборка python-service...
cd python-service
docker build -t python-service:latest .
if errorlevel 1 (
    echo Ошибка сборки python-service
    cd ..
    exit /b 1
)
cd ..

echo Сборка c-service...
cd c-service
docker build -t c-service:latest .
if errorlevel 1 (
    echo Ошибка сборки c-service
    cd ..
    exit /b 1
)
cd ..

echo Сборка rust-service...
cd rust-service
docker build -t rust-service:latest .
if errorlevel 1 (
    echo Ошибка сборки rust-service
    cd ..
    exit /b 1
)
cd ..

echo Готово! Образы собраны:
docker images | findstr /R "python-service c-service rust-service"