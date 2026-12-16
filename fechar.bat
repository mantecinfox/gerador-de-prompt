@echo off
set achou=0
taskkill /FI "WINDOWTITLE eq SGP-X" /T /F >nul 2>&1
if not errorlevel 1 set achou=1
taskkill /IM sgpx.exe /F >nul 2>&1
if not errorlevel 1 set achou=1
if "%achou%"=="0" (
  echo SGP-X nao estava aberto.
) else (
  echo SGP-X fechado.
)
pause
