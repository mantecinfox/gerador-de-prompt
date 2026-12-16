@echo off
cd /d "%~dp0."

echo.
echo  1  Abrir na frente
echo  2  Abrir em segundo plano
echo.
set /p opcao=Escolha 1 ou 2: 

if "%opcao%"=="1" goto frente
if "%opcao%"=="2" goto fundo
echo Opcao invalida.
pause
exit /b 1

:frente
call :checar
if errorlevel 1 exit /b 1
start "SGP-X" cmd /k pushd "%~dp0." ^& title SGP-X ^& target\debug\sgpx.exe
echo.
echo Janela do SGP-X aberta. Feche essa janela para parar.
echo Endereco: http://127.0.0.1:8088
pause
exit /b 0

:fundo
call :checar
if errorlevel 1 exit /b 1
start "SGP-X" /MIN cmd /k pushd "%~dp0." ^& title SGP-X ^& target\debug\sgpx.exe
echo.
echo SGP-X aberto minimizado na barra de tarefas.
echo Para parar, feche a janela SGP-X ou de dois cliques em fechar.bat
echo Endereco: http://127.0.0.1:8088
pause
exit /b 0

:checar
tasklist /FI "IMAGENAME eq sgpx.exe" | find /I "sgpx.exe" >nul
if not errorlevel 1 (
  echo SGP-X ja esta aberto. Use fechar.bat antes de abrir de novo.
  pause
  exit /b 1
)
if not exist "%~dp0target\debug\sgpx.exe" (
  echo Compilando o SGP-X...
  cargo build
  if errorlevel 1 (
    echo A compilacao falhou.
    pause
    exit /b 1
  )
)
exit /b 0
