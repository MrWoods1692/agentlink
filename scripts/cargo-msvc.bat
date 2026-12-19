@echo off
rem Load MSVC Build Tools environment so C dependencies (ring, sqlite) can compile on Windows.
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul
cargo %*
