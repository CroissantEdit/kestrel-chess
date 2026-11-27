@echo off
rem Starts Kestrel on Lichess via lichess-bot (tools\lichess-bot).
rem First run only:  START_LICHESS_BOT.bat -u   (upgrades the new account to a BOT account, then starts)
rem Stop the bot with Ctrl+C.
cd /d "%~dp0tools\lichess-bot"
"venv\Scripts\python.exe" lichess-bot.py %*
pause
