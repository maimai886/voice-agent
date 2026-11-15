#!/bin/zsh
# 在背景啟動 voice-coder（光球）和動漫女聲引擎。記錄寫在 logs/
cd "$(dirname "$0")"
export PATH="$HOME/.nodebrew/current/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"  # 從 App 啟動時 PATH 很短
mkdir -p logs
if [ -f logs/app.pid ] && kill -0 "$(cat logs/app.pid)" 2>/dev/null; then
  echo "voice-coder 已經開著了"
  exit 0
fi
if [ -d .venv-tts ] && ! { [ -f logs/tts.pid ] && kill -0 "$(cat logs/tts.pid)" 2>/dev/null; }; then
  nohup .venv-tts/bin/python tts_server.py >> logs/tts.log 2>&1 &
  echo $! > logs/tts.pid
fi
nohup .venv/bin/python app.py >> logs/app.log 2>&1 &
echo $! > logs/app.pid
echo "啟動中：右下角出現光球就能用（第一次載入模型約 10～30 秒）"
