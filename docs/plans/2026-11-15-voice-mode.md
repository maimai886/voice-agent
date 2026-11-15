# voice-coder 實作計畫

> 給執行的人：照順序一個任務一個任務做，每個任務做完跑測試。

**目標：** 坐在 Mac 前用講的跟「終端機」裡的 claude 對話開發。

**做法：** 背景程式（選單列圖示）負責聽、念、送文字；Claude Code 的 hook 把回覆、批准、選擇題交給背景程式。批准和選擇題由 hook 直接回答 Claude Code，不模擬按鍵。

**技術：** Python 3.11、mlx-whisper、Kokoro、sounddevice、rumps（選單列）、PyObjC（全域快捷鍵）、osascript（送文字進終端機）。

**設計：** `docs/specs/2026-11-15-voice-mode-design.md`

## 實作前查到的事（Claude Code 2.1.323）

- Stop hook 的輸入有 `last_assistant_message`，不用讀對話紀錄檔
- PermissionRequest hook 輸入：`tool_name`、`tool_input`；輸出
  `{"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "allow", "updatedInput": {...}}}}`
  或 `{"behavior": "deny", "message": "..."}`；不輸出任何東西就照常跳出批准畫面
- AskUserQuestion 的答案放在 `updatedInput.answers`，用題目文字當鍵、選項 label 當值；不在選項裡的文字當自訂答案
- 所以批准和選擇題不用按鍵，hook 等背景程式的答案再回給 Claude Code

## 全域規定

- 埠號 8770，只開 127.0.0.1
- 背景程式沒開或語音模式關著時，hook 0.5 秒內結束、不輸出任何東西
- 註解和念的句子用繁體中文白話，不用括號補充

---

### 任務 1：speakable.py（回覆整理成能念的文字）

- 產出：`to_speech(markdown: str) -> str`
- 規則：程式碼區塊整段換成「程式碼略過。」；表格整段換成「表格略過。」；網址換成「連結」；長路徑只留檔名；行內程式碼短的留內容、長的略過；拿掉 markdown 符號
- 測試：`tests/test_speakable.py`

### 任務 2：answers.py（講的話對應成答案）

- 產出：
  - `approval(text: str) -> str | None`，回 `'allow'`、`'deny'` 或 `None`（沒聽懂）
  - `choice(text: str, labels: list[str], multi: bool) -> str`，回選項 label；多選用「, 」連起來；對不到就回原文當自訂答案
  - `describe_permission(tool_name: str, tool_input: dict) -> str`，回「要執行指令 X，可以嗎？」這類句子
- 測試：`tests/test_answers.py`

### 任務 3：ears.py、mouth.py、hands.py

- `ears.py`：`Ears.hear(audio: np.ndarray) -> str`，從 companion-bot `hear.py` 複製幻聽過濾和有聲判斷，Whisper 提示詞改成程式開發用語
- `ears.py`：`Listener`，麥克風持續收音，偵測一句講完就呼叫 `on_utterance(audio)`；`paused` 時丟掉聲音
- `mouth.py`：`Mouth.say(text)` 一句一句念、`Mouth.stop()` 立刻停；`Mouth.beep(kind)` 播開始、結束提示音
- `hands.py`：`send_text(text: str, tty: str | None)`，用 Terminal 的 AppleScript 把文字送進跑 claude 的分頁
- 測試：`tests/test_ears.py` 測過濾規則；麥克風、喇叭、終端機手動測

### 任務 4：app.py 和 hooks/hook.py

- `app.py`：選單列圖示、⌃⌥V 開關語音模式、⌃⌥S 停止念、HTTP 端點 `POST /stop`、`POST /permission`、`GET /status`
- 狀態：`voice_on`、`pending`（等批准或等選擇時放題目和一個 `threading.Event`）
- `hooks/hook.py`：讀 stdin 的 JSON，依 `hook_event_name` POST 給背景程式，把回覆印到 stdout
- 測試：`tests/test_app.py` 用假的耳朵、嘴巴、手測 HTTP 端點和狀態切換；`tests/test_hook.py` 測背景程式沒開時馬上結束

### 任務 5：install.sh、start.sh、stop.sh、README

- `install.sh`：建 venv、裝套件、把 hook 加進 `~/.claude/settings.json`（先備份）
- `start.sh`：背景啟動、記錄寫到 `logs/app.log`
- 登記埠號 8770 到 `~/.claude/CLAUDE.md`

### 任務 6：整套實測

- 開一個「終端機」視窗跑 claude，打開語音模式，講一句要批准的小事，確認念出批准、回「好」後繼續、念出回覆
