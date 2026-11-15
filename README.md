# voice-coder

用講的操控 Claude Code。全部本機：聽寫 Whisper、語音 Kokoro。

## 第一次設定

1. 雙擊 `voice-coder.app`（可拖進「應用程式」或登入項目）
2. 跳出的「輔助使用」和「麥克風」詢問都允許（系統設定 → 隱私權與安全性 → 輔助使用 → 打開 voice-coder）
3. 右鍵光球 → 結束 voice-coder，再雙擊一次讓權限生效

hook 已裝在 `~/.claude/settings.json`（Stop、PermissionRequest），重裝跑 `./install.sh`。

## 操作

| 動作 | 方式 |
|---|---|
| 開始／結束語音模式 | 點光球、⌃⌥V、或說「Claude」 |
| 停止朗讀 | ⌃⌥S |
| 設定 | 右鍵光球：送到 App 或終端機、跟著動作移動、叫「Claude」喚醒、聲音 |

## 語音指令

| 說 | 結果 |
|---|---|
| 打開 haretabi 專案 | 在該資料夾開 Claude Code 對話（終端機模式會接續上次對話） |
| 開一個新專案叫 todo app | 建 `~/Desktop/project/personal/todo-app` 並開新對話 |
| 電腦，把音量調小 | 交給電腦助理（`claude -p`）操作 Mac |
| 結束語音模式／掰掰 | 關閉語音模式 |
| 其他 | 送進目前的 Claude Code 對話 |

批准和選擇題：說「好／不要」「第二個」，或右鍵選。

## 光球

灰＝關閉、藍＝在聽、青＝你在講、紫色軌道＝Claude 執行中、金＝朗讀、粉紅環＝等你回答。
語音模式中會飛到關注的位置：滑鼠旁、輸入框、Claude 視窗旁。

## 排錯

- 記錄：`logs/app.log`
- 測試：`.venv/bin/python -m pytest -q`
