@echo off
setlocal
set "PATH=%~dp0runtime\bin;%SystemRoot%\System32;%SystemRoot%"
set "GST_PLUGIN_PATH="
set "GST_PLUGIN_PATH_1_0="
set "GST_PLUGIN_SYSTEM_PATH=%~dp0runtime\lib\gstreamer-1.0"
set "GST_PLUGIN_SYSTEM_PATH_1_0=%~dp0runtime\lib\gstreamer-1.0"
set "GST_PLUGIN_SCANNER=%~dp0runtime\libexec\gstreamer-1.0\gst-plugin-scanner.exe"
set "GST_PLUGIN_SCANNER_1_0=%GST_PLUGIN_SCANNER%"
set "GST_REGISTRY=%LOCALAPPDATA%\LANCast\GStreamer\registry-x86_64.bin"
set "GST_REGISTRY_1_0=%GST_REGISTRY%"
if not exist "%LOCALAPPDATA%\LANCast\GStreamer" mkdir "%LOCALAPPDATA%\LANCast\GStreamer"
rem Keep the executable beside its private DLLs and give the plugin scanner a
rem deterministic working directory as well as a private registry/search path.
cd /d "%~dp0runtime\bin"
start "LANCast" "%~dp0runtime\bin\lancast.exe" %*
