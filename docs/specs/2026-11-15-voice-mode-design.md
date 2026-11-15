# voice-coder 設計：終端機 Claude Code 的語音對話模式

日期：2026-11-15
狀態：已確認，待拆實作步驟

## 目標

坐在 Mac 前，用講的跟 Claude 桌面版 App（或「終端機」裡的 `claude`）對話開發，像 Claude App 的語音對話：
按一下開始、一直聽、停頓就自動送出，Claude 回完念給我聽，按結束才停。

不做的事：
- 手機遠端使用
- 雲端語音服務（聽寫和語音全部本機）
- 另外加一層 AI 整理我講的話（講什麼就送什麼）

## 使用流程

1. 按快捷鍵 ⌃⌥V，或點選單列的麥克風圖示 → 進入語音模式，播一聲「叮」
2. 我講話，停頓約 1 秒 → Whisper 轉成繁體文字 → 貼進最前面的「終端機」視窗並按 Enter
3. Claude 回完 → 跳過程式碼區塊、表格、長路徑，把剩下的文字念出來
4. Claude 要批准（例如要跑 `npm install`）→ 念「要跑 npm install，可以嗎？」
   - 我講「好／可以／OK」→ hook 回答 Claude Code「允許」
   - 我講「不要／不行」→ hook 回答「拒絕」
5. Claude 出選擇題 → 念題目和每個選項
   - 我講「第一個／第二個…」或選項名稱 → hook 把那個選項當答案交回去
   - 講的不是任何選項 → 講的原文當自訂答案

2026-11-15 更新：查過 Claude Code 2.1.323，PermissionRequest hook 可以直接回答批准和選擇題，所以不用模擬按鍵；沒在語音模式時 hook 不回答，照常跳出畫面。
6. 再按一次 ⌃⌥V → 結束語音模式，播一聲「咚」

念的時候：
- 麥克風暫停，念完才繼續聽，避免把自己的聲音打進去
- 按 ⌃⌥S 立刻停止念（文字還在螢幕上）

## 架構

```
終端機裡的 claude
  ├ hook：回完（Stop）
  ├ hook：要批准（PermissionRequest，若版本沒有就用 Notification）
  └ hook：選擇題（PreToolUse，對象 AskUserQuestion）
        │  每個 hook 是一支小腳本，把要念的內容 POST 給背景程式
        ▼
voice-coder 背景程式（Python 3.11，只開在 127.0.0.1:8770）
  ├ 選單列圖示＋快捷鍵：開關語音模式、停止念
  ├ 耳朵：麥克風 → 偵測講完 → Whisper large-v3-turbo（mlx）→ 轉繁體
  ├ 嘴巴：Kokoro 正常人聲（不加 Pink 的機器人音效）
  ├ 狀態：目前是「一般」「等批准」「等選擇」哪一種
  └ 手：把文字或按鍵送進「終端機」（剪貼簿貼上＋osascript）
```

## 零件和檔案

| 檔案 | 做什麼 |
|---|---|
| `app.py` | 背景程式進入點：選單列、快捷鍵、HTTP 端點、把各零件串起來 |
| `ears.py` | 錄音、偵測講完、Whisper 轉文字、去掉 Whisper 幻聽（從 companion-bot `hear.py` 複製需要的部分） |
| `mouth.py` | Kokoro 念文字、可中途停止（從 companion-bot `pink_voice.py` 複製，拿掉音效） |
| `speakable.py` | 把 Claude 的回覆整理成能念的文字：去程式碼區塊、表格、長路徑、markdown 符號 |
| `answers.py` | 等批准或等選擇時，把我講的話對應成按鍵（「好」→ 1、「第二個」→ 2） |
| `hands.py` | 把文字或按鍵送進最前面的「終端機」視窗 |
| `hooks/*.py` | 三支 hook 腳本，讀 Claude Code 傳來的 JSON，POST 給背景程式 |
| `install.sh` | 建 venv、裝套件、把 hook 加進 `~/.claude/settings.json`（先備份原檔） |

耳朵和嘴巴用複製，不從 companion-bot 引用：兩個專案各自改，不會互相弄壞。

## 資料流細節

- **回完**：Stop hook 拿到對話紀錄檔路徑，讀最後一則 Claude 的文字，交給 `speakable.py` 整理後念。
- **要批准**：hook 拿到工具名稱和指令，組成一句「要跑 X，可以嗎？」念出來，狀態改成「等批准」。
- **選擇題**：PreToolUse hook 拿到題目和選項，念出來，狀態改成「等選擇」。
- **我講話時**：狀態是「一般」就整句貼上加 Enter；狀態是「等批准／等選擇」就交給 `answers.py` 轉按鍵，對應不到就念「沒聽懂，請說第幾個」。
- **hook 不能卡住 Claude**：hook 腳本只負責 POST、0.5 秒內結束；背景程式沒開時直接結束，不報錯。

## 錯誤處理

| 情況 | 做法 |
|---|---|
| 背景程式沒開 | hook 靜默結束，Claude Code 照常用 |
| 最前面不是「終端機」 | 先切到「終端機」再貼；沒有開「終端機」就念「找不到終端機」 |
| Whisper 聽到空白或幻聽 | 丟掉，不送出 |
| 沒給「輔助使用」權限 | 選單列圖示變紅，點開說明要去哪裡開 |
| 回覆很長 | 全部念，⌃⌥S 可以停 |

## 測試

- `speakable.py`、`answers.py`：純文字轉換，用 pytest 測各種回覆和講法
- hook 腳本：餵假的 JSON，確認 POST 內容正確、背景程式沒開時 0.5 秒內結束
- `hands.py`：手動測，開一個「終端機」視窗確認文字和按鍵進得去
- 整套：語音模式開著，請 Claude 做一件要批准的小事，從講話到念完走一遍

## 要先確認的事（實作第一步）

1. Claude Code 2.1.323 的 PermissionRequest hook 給哪些欄位；沒有就改用 Notification hook
2. 批准畫面和選擇題畫面，按數字鍵是否直接選定，還是要再按 Enter
3. Stop hook 的對話紀錄檔格式，怎麼拿最後一則文字

## 設定

- 埠號 8770：先登記到 `~/.claude/CLAUDE.md` 的埠號表再用
- 系統設定給背景程式「麥克風」和「輔助使用」權限（一次）

## 2026-11-15 更新：支援桌面版 App

使用者平常用 Claude 桌面版 App。hook 在桌面版一樣會觸發，所以念回覆、批准、選擇題不用改。
送話改成：預設切到 Claude App、貼上、按 Enter（要「輔助使用」權限）；hook 回報過終端機分頁時才送進那個分頁。
