@echo off
setlocal
set "PATH=%~dp0runtime\bin;%SystemRoot%\System32;%SystemRoot%"
set "GST_PLUGIN_PATH="
set "GST_PLUGIN_PATH_1_0="
set "GST_PLUGIN_SYSTEM_PATH=%~dp0runtime\lib\gstreamer-1.0"
set "GST_PLUGIN_SYSTEM_PATH_1_0=%~dp0runtime\lib\gstreamer-1.0"
set "GST_PLUGIN_SCANNER=%~dp0runtime\libexec\gstreamer-1.0\gst-plugin-scanner.exe"
start "LANCast" "%~dp0lancast.exe" %*
