# 從 Python 版（voice-coder）換到原生版 voice-agent（Rust）

原生版叫 voice-agent，放在 `desktop/`。舊的 Python 版完全沒改，隨時可以換回去。

## 先做這幾步（Mac，第一次換過去）

1. 結束舊版：在舊的光球上按右鍵 → 「結束 voice-coder」。它會順便關掉動漫女聲引擎。
   - 兩個版本用同一個埠號（8770 給 hook、8771 給動漫女聲），同時只能開一個。舊版沒關，voice-agent 會跳「voice-agent 已經開著」然後結束。
2. 在 Finder 打開 `desktop/dist/`，雙擊「voice-agent」。
3. 會先跳一個說明視窗，寫著要哪些權限。按「好」。
4. 系統跳出「voice-agent 想要使用輔助使用功能來控制這部電腦」→ 按「打開系統設定」。
5. 在「系統設定 → 隱私權與安全性 → 輔助使用」打開「voice-agent」的開關，輸入密碼或用 Touch ID。
6. 不用重開：幾秒內 voice-agent 會自己發現權限打開了，fn 快捷鍵和打字功能就能用（記錄 `logs/native.log` 會寫「輔助使用權限已開啟」）。
7. 第一次開始語音模式（點光球或按快捷鍵）時，系統問麥克風 → 按「允許」。
8. 第一次用「傳送到終端機」時，系統問能不能控制「終端機」→ 按「好」。

之後都不會再問。從這一版起，App 的簽章只認識別碼 `com.voicecoder.native`，不認檔案內容，所以之後重新編譯（`./bundle-mac.sh`）權限會留著。
**例外（只有這一次）**：先前給「voice-coder 原生版」的權限是綁在那個檔案的內容上，這一版一定認不得。請到「輔助使用」選舊的那一筆按「−」移除，再照第 3～6 步給新的 voice-agent。

## 換回舊版

1. 選單列小光球圖示 → 「結束 voice-agent」（或光球右鍵 → 「結束 voice-agent」）。
2. 雙擊專案資料夾裡原本的 `voice-coder.app`。

設定、記憶、對話紀錄兩邊共用同一份，換來換去都還在。

## 什麼搬到哪裡

| 舊版（Python） | 原生版（Rust，`desktop/src/`） |
|---|---|
| app.py（主程式、光球視窗） | main.rs（winit 視窗、事件迴圈）、gpu.rs（GPU 畫光球）、present.rs（透明、層級、對話框） |
| ui/orb.html（光球動畫） | orb.rs（動畫一行一行移植）＋ gpu.rs（著色器） |
| controller.py | controller.rs |
| brain.py、memory.py、history.py | brain.rs、memory.rs、history.rs（提示詞一字不改，從 brain.py 匯出成 prompts/brain_system.txt） |
| ears.py（mlx-whisper、斷句、過濾） | ears.rs（whisper-rs、同樣的斷句和過濾）、audio.rs（cpal 麥克風和喇叭） |
| mouth.py（切句、快取、提示音、播放） | mouth.rs |
| hands.py、screen.py、motion.py 的找視窗部分 | automation/mac.rs（Windows：automation/win.rs） |
| motion.py（飛到哪、彈簧動畫） | motion.rs |
| hotkey.py | hotkey.rs |
| menu.py（右鍵選單） | menu.rs（muda 原生選單）＋ 設定視窗 settings/（Slint）＋ 系統匣圖示 |
| server.py | server.rs（路徑、回傳格式都一樣，舊的 hooks/hook.py 不用改） |
| commands.py、answers.py、speakable.py、projects.py、apps.py、launcher.py、assistant.py、settings.py | 同名的 .rs |
| start.sh、stop.sh、voice-coder.app（AppleScript） | dist/voice-agent.app（自己帶設定視窗 voice-agent-settings；結束時一起關掉聲音小服務） |

## 兩邊共用的東西

- `settings.json`（格式一樣）
- `brain_memory.md`（大腦的記憶）、`logs/對話紀錄/`
- `voices/`、`tts_server.py`、`.venv-tts`（動漫女聲引擎）
- `.venv`（原生版只拿來跑 Kokoro 小服務）
- `hooks/hook.py` 和 `~/.claude/settings.json` 裡的 hook（Mac 不用重裝）

## 還留在 Python 的部分，為什麼

| 部分 | 原因 |
|---|---|
| 動漫女聲（Qwen3-TTS，舊版 tts_server.py） | 這個模型只有 Python／MLX 版，Rust 沒有能跑它的套件 |
| 一般女聲／男聲（Kokoro，新的 desktop/tts/kokoro_server.py） | 中文發音要靠 Python 的 misaki＋pypinyin（詞典、破音字），Rust 版做出來會比較差。這次沒做 Rust 版 |

兩個都由原生版自動開、自動關（標準輸入一斷就結束），不用自己管。

## 平台各自的部分

| 功能 | Mac | Windows |
|---|---|---|
| 找輸入框、貼上、讀螢幕 | 輔助使用（AXUIElement） | UI Automation（Rust 的 uiautomation 套件）＋ SendInput（enigo） |
| 光球透明視窗 | Metal | DirectX 12＋DirectComposition |
| 只按一個修飾鍵當快捷鍵、錄新快捷鍵 | NSEvent 全域監聽 | 低階鍵盤鉤子 |
| 一般組合鍵 | global-hotkey | global-hotkey |
| 聽寫 | whisper.cpp＋Metal | whisper.cpp（CPU） |
| hook | 舊版 hooks/hook.py | `voice-agent.exe --hook`（舊的 hook.py 在 Windows 找不到終端機） |
| 動漫女聲 | 有 | 沒有（只有 Kokoro 的兩個聲音） |

## 已經驗證的（Mac）

- 32 個測試全過（`cargo test --release --workspace`），包括 hook 和設定視窗的通訊格式。
- 光球畫面和網頁版比對：`compare/orb-左網頁版-右原生版.png`。
- GPU 光球真的出現在螢幕上、背景透明、浮在最上層、滑鼠不在光球上時點擊會穿過去、沒有 Dock 圖示：`compare/orb-視窗實際畫面.png`。
- 光球邊緣修正後（第一版有灰框和髒邊）：用同一條 GPU 管線畫到離屏圖，和網頁版（同一組亂數）疊在白、灰、黑、格子底上比，
  `compare/fix-*.png`（每張左網頁版、右原生版；由上到下白、灰、黑、格子）。平均差 0.7～2.4（滿分 255），邊框沒有多出任何東西。
- 不出聲、不開麥克風的測試：大腦回覆、Kokoro 產生聲音、舊版 hook.py 的 Stop（念重點）和批准（說「好」回 allow）都通。
- 設定視窗能連上、每秒更新狀態（用假的伺服器測）。
- 聽寫速度（同一批檔案，M2）：small 0.24～0.41 秒（舊版 0.19～0.40）；large-v3-turbo 1.07～1.21 秒（舊版 0.90～1.05）。
- 閒置 CPU：原生版約 10～15%（GPU 每秒畫 60 格，每格畫圖約 0.2 毫秒）；舊版 Python 8%＋WebKit 約 42%。記憶體：原生版 2.4 GB，舊版 Python 4.9 GB。

## 還沒測的（要你自己試）

舊版開著語音模式、會把聽到的話送進 Claude，所以這些都沒有實際跑：

1. 快捷鍵（fn）開關語音模式、按住說話、⌃⌥S 停止朗讀
2. 點光球開關、右鍵選單、選單列小光球圖示的選單
3. 麥克風收音 → 轉文字 → 送進 Claude App 的輸入框（要輔助使用權限）
4. 「傳送到終端機」打字進跑 claude 的分頁
5. 念出聲音（動漫女聲和一般女聲）、插話打斷
6. 讀螢幕（大腦知道你在哪個對話）、光球飛到輸入框和 Claude 視窗旁
7. 設定視窗的樣子（字、版面），按下去設定有沒有變
8. Windows 的所有東西（見 README-Windows.md）

## 重新打包

```
cd desktop
./bundle-mac.sh
```

約 2～5 分鐘（第一次 10 分鐘以上）。會用 `nice -n 19` 和最多 4 個編譯工作，負載高於 6 時只用 2 個。
