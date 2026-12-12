@echo off
call "%ProgramFiles%\Microsoft Visual Studio\2022\Enterprise\VC\Auxiliary\Build\vcvars64.bat" || exit /b 1
python graphics\prepare-shaders.py || exit /b 1
fxc /nologo /T vs_5_0 /E main /Fh vert.h /Vn vsLuma graphics\surface.hlsl || exit /b 1
fxc /nologo /T ps_5_0 /E main /Fh card.h /Vn psCard card.hlsl || exit /b 1
fxc /nologo /T ps_5_0 /E main /Fh control.h /Vn psControl control.hlsl || exit /b 1
fxc /nologo /T ps_5_0 /E main /Fh inspect.h /Vn psInspect inspect.hlsl || exit /b 1
cl /std:c++17 /utf-8 /DUNICODE /D_UNICODE /EHsc /O2 /MT /I. graphics\main.cpp /Fe:LumaDock.exe /link /SUBSYSTEM:WINDOWS
