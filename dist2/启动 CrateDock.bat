@echo off
chcp 65001 >nul
cd /d "%~dp0"
title CrateDock - 工具坞
echo ============================================
echo   CrateDock 工具坞
echo ============================================
echo.
echo 正在启动，浏览器会自动打开...
echo 服务地址: http://127.0.0.1:47821/
echo.
echo 使用完毕后，关闭本窗口即可停止服务。
echo.
cratedock-server.exe
