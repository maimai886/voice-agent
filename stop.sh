#!/bin/zsh
# 關掉 voice-coder 和動漫女聲引擎
cd "$(dirname "$0")"
for name in app tts; do
  if [ -f logs/$name.pid ] && kill "$(cat logs/$name.pid)" 2>/dev/null; then
    echo "已關掉 $name"
  fi
  rm -f logs/$name.pid
done
