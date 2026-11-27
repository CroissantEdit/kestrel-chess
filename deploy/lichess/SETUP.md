# Run Kestrel on Lichess (Windows)

The bot runs from `tools\lichess-bot` with the config in `deploy\lichess\config.yml` (Threads 4, Hash 256,
pondering, online opening books and tablebases, one game at a time, standard chess, bullet to classical,
casual and rated, accepts bots and humans, auto-challenges other bots).

## One-time install (from a fresh clone)

Needs Python 3.11+ and Git. From the repository folder in PowerShell:

```powershell
git clone https://github.com/lichess-bot-devs/lichess-bot tools\lichess-bot
py -m venv tools\lichess-bot\venv
tools\lichess-bot\venv\Scripts\python.exe -m pip install -r tools\lichess-bot\requirements.txt
Copy-Item deploy\lichess\config.yml tools\lichess-bot\config.yml
New-Item -ItemType Directory -Force tools\lichess-bot\engines | Out-Null
Copy-Item <downloaded kestrel-x86-64-v3.exe> tools\lichess-bot\engines\kestrel.exe
```

`tools\lichess-bot` is git-ignored, so the token you put in its `config.yml` never gets committed.

## Steps

1. **New account.** In a private browser window, create a new Lichess account for the bot. Do not play
   any game on it: only accounts with no games can become bot accounts.
2. **Token.** Logged in as the bot account, open
   <https://lichess.org/account/oauth/token/create?scopes[]=bot:play&description=Kestrel>, create the token
   and copy it (Lichess shows it only once).
3. **Paste the token.** Open `tools\lichess-bot\config.yml` and replace `YOUR_LICHESS_BOT_TOKEN` on the first
   line with the token, keeping the quotes. Never share this file.
4. **Upgrade and start (first time).** In PowerShell:
   ```powershell
   cd <folder of this repository>
   .\START_LICHESS_BOT.bat -u
   ```
   This turns the account into a BOT account (permanent) and starts the bot. The log should say it is
   connected and waiting for challenges.
5. **Test it.** From your normal account, open `https://lichess.org/@/<bot name>` and send a casual 3+2 challenge.
6. **Later runs.** Double-click `START_LICHESS_BOT.bat` (no `-u`). Stop with Ctrl+C.

## Getting games and a rating

Few people challenge a new bot, so let it challenge other bots: in `tools\lichess-bot\config.yml`, under
`matchmaking:`, change `allow_matchmaking: false` to `true`, then restart. It will challenge bots within
`opponent_rating_difference` (300) at 1+1, 1+2, 3+1 or 3+2.

## Keep it online

- The PC must stay on: Settings → System → Power → Screen and sleep → "When plugged in, put my device to sleep" = Never.
- Each game uses 4 CPU threads (plus pondering on the opponent's time). On a PC used only for chess you can try
  `Threads: 6`. Do not use all 12.
- Optional auto-start: Task Scheduler → Create Task → trigger "At log on" → action "Start a program" =
  `START_LICHESS_BOT.bat` in the repository folder.

## Troubleshooting

- **"not a bot account"**: run step 4 with `-u`. If the upgrade fails, the account has already played a game; create another.
- **401 / token errors**: the token is wrong or lacks the `bot:play` scope; make a new one (step 2).
- **Loses on time**: raise `Move Overhead` under `uci_options` from 300 to 500.
- **Engine does not start**: check that `tools\lichess-bot\engines\kestrel.exe` exists and runs when double-clicked
  (type `quit` to close it).
- **New engine version**: copy the new `kestrel.exe` over `tools\lichess-bot\engines\kestrel.exe` while the bot is stopped.
