# voice-agent：Windows 安裝和打包

> **還沒在真的 Windows 上跑過。** 在 Mac 上只確認過程式碼能過 Windows 的編譯檢查（`cargo check --target x86_64-pc-windows-msvc`，聽寫的 whisper.cpp 除外），
> 和 Windows 專用部分的單元測試寫好了（要在 Windows 上跑）。第一次照下面做，有錯請把畫面或 `logs\native.log` 給 Claude 看。

## 需要先裝的東西（約 30～60 分鐘，大多在等下載）

1. **Visual Studio 2022 Build Tools**：勾「使用 C++ 的桌面開發」。編 Rust 和 whisper.cpp 都要。
2. **Rust**：到 https://rustup.rs 下載 `rustup-init.exe`，一路按 Enter。
3. **CMake**：https://cmake.org/download/ 的 Windows x64 Installer，安裝時選「加到 PATH」。
4. **LLVM**（whisper.cpp 產生 Rust 介面要用）：`winget install LLVM.LLVM`，再到「系統內容 → 環境變數」新增 `LIBCLANG_PATH` = `C:\Program Files\LLVM\bin`。
5. **Python 3.11**：https://www.python.org/downloads/windows/ ，安裝時勾「Add python.exe to PATH」。
6. **Claude Code**：用官方的 Windows 安裝方式裝（會有 `claude.exe`）。原生版不會用 `claude.cmd`，因為講的話經過 cmd.exe 可能被當成指令執行。
7. **Git**：`winget install Git.Git`（Claude Code 在 Windows 也需要）。

## 放專案

把整個 `voice-coder` 資料夾複製到 Windows，例如 `C:\Users\你\Desktop\project\personal\voice-coder`。
資料夾裡如果有從 Mac 複製過來的 `.venv`、`.venv-tts`，**刪掉**（Mac 的檔案在 Windows 不能用）。

## 下載聽寫模型（約 2.1 GB）

在 PowerShell：

```
cd C:\Users\你\Desktop\project\personal\voice-coder\desktop
mkdir models
curl.exe -L -o models\ggml-small.bin https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin
curl.exe -L -o models\ggml-large-v3-turbo.bin https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin
```

## 裝念稿用的 Python 環境（Kokoro）

```
cd C:\Users\你\Desktop\project\personal\voice-coder
py -3.11 -m venv .venv
.venv\Scripts\pip install kokoro==0.9.4 "misaki[zh]==0.9.4" soundfile numpy "setuptools<70"
```

第一次念的時候會從網路下載 Kokoro 模型（約 330 MB）。
Windows 沒有動漫女聲（那個模型只能在 Apple 晶片跑），聲音只有「一般女聲」和「一般男聲」。

## 編譯、打包（第一次約 20～40 分鐘）

```
cd C:\Users\你\Desktop\project\personal\voice-coder\desktop
.\build-windows.ps1
```

做好的程式在 `desktop\dist\voice-agent\`：`voice-agent.exe`（光球）、`voice-agent-settings.exe`（設定視窗）。
程式會用編譯時的專案資料夾找模型、聲音、記憶。專案資料夾搬家的話，要重新編譯，或設環境變數 `VOICE_CODER_HOME` 指到新位置。

## 讓 Claude Code 把回覆交給 voice-agent（只做一次）

```
desktop\dist\voice-agent\voice-agent.exe --install-hooks
```

會先備份 `%USERPROFILE%\.claude\settings.json`，再加上 Stop、PermissionRequest、UserPromptSubmit 三個 hook。

## 第一次打開

1. 雙擊 `desktop\dist\voice-agent\voice-agent.exe`。
2. 如果跳出「Windows 已保護您的電腦」：按「其他資訊」→「仍要執行」（程式沒有付費簽章）。
3. 右下角出現光球，工作列右邊的小圖示區也有一顆小光球。
4. 麥克風：「設定 → 隱私權與安全性 → 麥克風」，打開「麥克風存取」和「讓傳統型應用程式存取您的麥克風」。
5. 快捷鍵預設是 **Ctrl+Alt+V**（Windows 沒有 fn 鍵）。在光球上按右鍵 → 快捷鍵，可以換成「右 Alt」或錄一個新的。
   從 Mac 複製過來的 `settings.json` 如果設成 fn，在 Windows 不會有反應，請重選一個。
6. 停止朗讀：**Ctrl+Alt+S**。

## Windows 跟 Mac 不一樣的地方

- 「傳送到終端機」：Windows Terminal 只能找到視窗，找不到分頁。話會打進那個視窗目前選著的分頁。請讓跑 claude 的分頁保持在最前面。
- 找 Claude App 的輸入框靠 UI Automation。如果 Claude App 的介面在 Windows 上名稱不一樣，會說「送出失敗」，記錄裡會寫「找不到輸入框」。
- 光球用 DirectX 12 畫，背景透明靠 DirectComposition。如果光球變成黑色方塊或不出現，設環境變數 `VOICE_CODER_CPU_ORB=1` 改用 CPU 畫（這條備用路也還沒在 Windows 試過）。

## 出問題時看哪裡

- 光球的記錄：`voice-coder\logs\native.log`
- Kokoro 的記錄：`voice-coder\logs\kokoro.log`
