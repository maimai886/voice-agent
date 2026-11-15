# 在 Windows 上打包（還沒在真的 Windows 上跑過）：編譯光球和設定視窗，放進 dist\voice-agent\
# 用法：在 PowerShell 裡 cd 到 desktop 資料夾，執行 .\build-windows.ps1
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$env:CARGO_BUILD_JOBS = "4"
cargo build --release --workspace
New-Item -ItemType Directory -Force "dist\voice-agent" | Out-Null
Copy-Item "target\release\voice-agent.exe", "target\release\voice-agent-settings.exe" "dist\voice-agent\" -Force
Write-Host "打包好了：$PSScriptRoot\dist\voice-agent\voice-agent.exe"
