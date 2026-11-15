# 進度（原生 Rust 版）

每完成一段就更新這裡。中斷後從這裡接著做。

## 方向
- 09:30 老闆改方向：不用 Tauri／網頁，改成純 Rust 原生畫面。Tauri 骨架已刪掉（只在 desktop/ 裡）。
- 舊的 Python 版完全不動，照常在跑（app.py、tts_server.py）。

## 工具
- Rust 1.100（rustup，使用者層級，~/.cargo、~/.rustup；rustup 自己在 ~/.zshenv、~/.profile 加了一行）
- Windows 目標 x86_64-pc-windows-msvc（只拿來 cargo check）
- cmake：裝在 desktop/.tools/venv（pip 版，不是 Homebrew），編 whisper.cpp 用。編譯時要設 CMAKE=desktop/.tools/venv/bin/cmake
- 模型：desktop/models/ggml-small.bin、ggml-large-v3-turbo.bin（whisper.cpp 格式）

## 階段
- [x] 0 讀完舊版程式
- [x] 1 裝 Rust
- [x] 2 Cargo 專案、相依套件第一次編譯（2 分鐘）
- [x] 3 純邏輯移植：指令、批准、念稿整理、記憶、對話紀錄、專案、設定、App 搜尋（含測試）
- [x] 4 中控、大腦（claude -p 常駐）、電腦助理、hook 用的本機 HTTP（127.0.0.1:8770）
- [ ] 5 耳朵：cpal 收音、斷句、whisper-rs；延遲和舊版比較
- [ ] 6 嘴巴：念稿切句、動漫女聲（舊 tts_server）、Kokoro（Rust 試做 vs Python）、提示音
- [ ] 7 光球：winit 透明視窗＋自己畫的粒子動畫（移植 orb.html）、移動、點擊穿透
- [ ] 8 Mac 自動化：輔助使用找輸入框、貼上送出、讀螢幕、視窗位置
- [ ] 9 快捷鍵、右鍵選單
- [ ] 10 Mac 實際跑、打包 .app
- [ ] 11 Windows：cargo check、README-Windows.md、MIGRATION.md

## 記錄
- 09:52 全部模組寫完，cargo build --release 成功，cargo test 29 個全過。
  - 程式在 desktop/src/：controller、brain、ears（whisper-rs）、mouth、audio（cpal）、orb（畫面）、motion、hotkey、menu（muda）、present（視窗貼圖）、automation/mac.rs、server（hook 用 HTTP）、sidecar
  - 聲音還留在 Python：舊版 tts_server.py（動漫女聲）、desktop/tts/kokoro_server.py（Kokoro）
  - 下一步：畫面和網頁版比對、實際跑起來、量延遲、Windows 的 automation/win.rs
- 09:58 光球畫面比對：desktop/compare/orb-左網頁版-右原生版.png（五種狀態，左 orb.html 用無頭 Chrome 畫、右 Rust 畫），幾乎一樣。每格 0.3～0.6 毫秒。
- 09:59 聽寫延遲（同一批檔案，M2）：
  - small：mlx 0.19～0.40 秒；whisper-rs（Metal＋flash attention）0.24～0.41 秒
  - large-v3-turbo：mlx 0.90～1.05 秒；whisper-rs 1.07～1.21 秒
- 10:00 實際跑（隔離設定、不出聲、不開麥克風、埠 8773）：大腦回覆、Kokoro 產生聲音、舊版 hooks/hook.py 的 Stop（念重點）和 PermissionRequest（說「好」→ 回 allow）都通。網頁來的請求（有 Origin）回 403。
  - 閒置 CPU：原生版約 7%；舊版 Python 8%＋WebKit 約 42%。記憶體：原生版 2.4 GB（兩個聽寫模型），舊版 Python 4.9 GB。
  - 還沒解決：Mac 上光球視窗用 CALayer 貼圖，系統回報視窗 163×163、截到的是空白 → 畫面還沒真的顯示出來。
- 10:05 老闆改用 Makepad 畫光球、Slint 做設定。先查 Makepad 1.0.0 原始碼（makepad-platform），結果：
  | 需求 | Mac | Windows |
  |---|---|---|
  | 無邊框 | 不行：固定是有標題列、可縮放的視窗 | 有 WS_POPUP，但也有縮放框 |
  | 透明背景 | 不行：CAMetalLayer 背景寫死黑色、不透明 | 不行：交換鏈 DXGI_ALPHA_MODE_IGNORE |
  | 永遠在最上層 | 不行：SetTopmost 在 Mac 是空的 | 可以 |
  | 點擊穿透 | 沒有這個功能 | 沒有這個功能 |
  | 不顯示在 Dock／工作列 | 可以（show_in_dock(false)） | 不行：固定 WS_EX_APPWINDOW |
  | 畫進 winit 視窗 | 不行：Makepad 自己建視窗，畫圖和視窗綁在一起 | 同左 |
  → 不改 Makepad 原始碼就做不出現在的光球。已停下，等決定。
- 10:15 決定 A：光球視窗用 winit，畫面用 wgpu 著色器（src/gpu.rs；Mac 是 Metal，Windows 是 DX12＋DirectComposition 透明交換鏈）。CPU 畫法留著當備用（GPU 開不起來或設 VOICE_CODER_CPU_ORB）。
  - 粒子外圈改成柔和的高斯光暈（GPU 才有），比網頁版亮一點、柔一點。
  - 先前「163×163 空白」是螢幕鎖著時系統給的假資料，不是程式問題。
  - 已驗證（Mac）：GPU 畫面讀回來正確；系統合成後的視窗截圖有光球、背景透明（compare/orb-視窗實際畫面.png）；
    視窗層級 25（跟舊版一樣浮在最上層）、滑鼠不在光球上時點擊穿透、沒有 Dock 圖示、在聽的時候跟著滑鼠飛。
  - 修掉：結束時 whisper.cpp 的 Metal 報錯（改用 _exit）。
- 10:20 權限規則（老闆一直被問「允許輔助使用」，是我的測試造成的：每次重新編譯的執行檔，系統都當成新程式）：
  - 開發時一律不跳詢問：只用 AXIsProcessTrusted 檢查，沒權限就安靜地跳過自動化（找輸入框、打字、讀螢幕、按鍵監聽）。
  - 這個對話之後不再執行任何會碰到輔助使用、輸入監控、螢幕錄製、麥克風的程式；那些路徑只用假資料測。
  - 只有老闆自己打開正式的 .app 時問一次：先跳一個中文說明（要哪些權限、為什麼），再請系統問。
  - 拿掉了測試用的「截自己的視窗」（那會碰到螢幕錄製）。
- 10:27 完成：
  - [x] 系統匣小光球圖示（開始／結束對話、停止朗讀、設定…、結束），右鍵選單多了「設定…」
  - [x] Slint 設定視窗 voice-coder-settings（另一個程式），透過 127.0.0.1 的 /settings 讀狀態、送「按了哪一項」（代號和右鍵選單一樣）
  - [x] dist/voice-coder 原生版.app（兩個執行檔、圖示、麥克風說明、ad-hoc 簽章，24 MB）：./bundle-mac.sh
  - [x] Windows：automation/win.rs（UI Automation＋SendInput）、低階鍵盤鉤子、DirectComposition 透明畫面、voice-coder.exe --hook／--install-hooks、build-windows.ps1
        cargo check --target x86_64-pc-windows-msvc 通過（光球程式不含 whisper.cpp；設定視窗完整）
  - [x] README-Windows.md、MIGRATION.md
  - 最後一次：Rust 測試 32 個全過、舊版測試 96 個全過、重新打包 .app
  - 沒做：Kokoro 的 Rust 版（老闆說這次跳過，聲音照用 Python 小服務）
- 10:45 老闆試用回報：光球邊緣髒、有框、跟舊的不像。修正：
  - 原因：Mac 的 Metal 圖層「PostMultiplied」其實只是設成不透明＝否，系統照預乘透明度合成；我卻在貼到視窗前把顏色除以透明度。
    透明度很低的地方（光暈外圈、拖尾留下的 1/255 殘影）顏色被放大幾十倍 → 看起來一圈髒邊、整個視窗一個淡淡的框。
  - 改成從頭到尾預乘透明度，貼到視窗不再除回去；拿掉我加的高斯光暈，實心圓、漸層、圓環照 canvas 原樣；很小的粒子亮度照面積算。
  - 驗證：同一條 GPU 管線畫到離屏圖 vs 無頭 Chrome 畫的網頁版（同一組亂數，181 格），疊在白、灰、黑、格子底：compare/fix-*.png，平均差 0.7～2.4／255，邊框沒有多出東西。
  - 輔助使用權限改成每 2 秒檢查一次（不跳詢問），一開就啟用 fn 快捷鍵和自動化，不用重開。
  - 改名 voice-agent：dist/voice-agent.app、選單、系統匣、設定視窗、說明文件、執行檔（voice-agent、voice-agent-settings）。識別碼不變（com.voicecoder.native）。
  - 簽章改成只認識別碼（designated => identifier），之後重新編譯權限會留著；這一次因為舊的權限綁在舊檔案內容上，要重給一次。
  - 專案根目錄 .gitignore、settings.example.json（準備放上 GitHub 的 voice-agent）。
