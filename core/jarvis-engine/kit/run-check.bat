@echo off
setlocal
cd /d "%~dp0"
title Jarvis speech check
echo.
echo  Jarvis speech check
echo  -------------------
echo  This takes about 5-10 minutes. It does not use the microphone or the internet.
echo  Please leave this window open until it says DONE.
echo.
if exist report.txt del report.txt
if exist error.txt del error.txt
jarvis-transcribe.exe --report clips --out report.txt 2> error.txt
if errorlevel 1 goto failed
if not exist report.txt goto failed
for %%F in (error.txt) do if %%~zF==0 del error.txt
echo.
echo  DONE. Please send back the file report.txt from this folder.
echo.
if not defined JARVIS_CHECK_NO_PAUSE pause
exit /b 0

:failed
echo.
echo  FAILED. Please send back error.txt (and report.txt, if it exists) from this folder.
echo.
if not defined JARVIS_CHECK_NO_PAUSE pause
exit /b 1
