@echo off
setlocal
echo ==============================================================
echo  SolidCraft KS/JIS IFX Family Table Library Generator (v0.15.1)
echo ==============================================================
echo.
echo [Step 1] Select library size to generate into .\ifx-lib\ :
echo   [1] Quick (M3-M12, 5 main bolt types + all washers/nuts: 40 files)
echo   [2] Core  (M3-M16, all 11 bolt types + all washers/nuts: 93 files)
echo   [3] Full  (M3-M30, all 11 bolt types + all washers/nuts: 126 files)
echo   [4] Washers Only (fast update for dual-state flat/helical spring_jis_b1251.sc: 2 files)
echo.
set /p CHOICE="Enter 1, 2, 3, or 4 [default=2]: "
set PROF=core
set ONLY=all
if "%CHOICE%"=="1" set PROF=quick
if "%CHOICE%"=="3" set PROF=full
if "%CHOICE%"=="4" set ONLY=washers

echo.
echo [Step 2] Select thread detail quality :
echo   [1] High Quality (3D Modeled Helical Threads + ISO 3508 Runout + ISO 4753 Tip) [Recommended]
echo   [2] Lightweight  (Cosmetic Threads + ISO 4753 Tip Chamfer, faster for huge assemblies)
echo.
set /p TCHOICE="Enter 1 or 2 [default=1]: "
set THREADS=modeled
if "%TCHOICE%"=="2" set THREADS=cosmetic

echo.
echo [Step 3] Select surface PBR finish :
echo   [1] Realistic (Dark Alloy Steel for SHCS/Low/Button/SetScrew/SpringWasher + Satin Stainless for Hex/Flange/Screws/Nuts)
echo   [2] All Satin Stainless Steel
echo   [3] All Dark Alloy Carbon Steel
echo.
set /p FCHOICE="Enter 1, 2, or 3 [default=1]: "
set FINISH=realistic
if "%FCHOICE%"=="2" set FINISH=stainless
if "%FCHOICE%"=="3" set FINISH=dark

echo.
echo Generating IFX Family Table library (profile=%PROF%, only=%ONLY%, threads=%THREADS%, finish=%FINISH%)...
python tools\generate_ifx_library.py --profile %PROF% --only %ONLY% --threads %THREADS% --finish %FINISH% --out ifx-lib --workers 4
if errorlevel 1 (
    echo.
    echo [ERROR] Library generation failed.
    echo Make sure Python 3 and solidcraft-cli.exe are installed.
    echo You can also set SOLIDCRAFT_CLI="C:\Program Files\SolidCraft\solidcraft-cli.exe".
    pause
    exit /b 1
)

echo.
echo ==============================================================
echo  DONE! Generated high-detail family table library in: %CD%\ifx-lib
echo  In SolidCraft Preferences ^> Plugins ^> Install v0.15.1 ZIP:
echo   1) Allow [file] command group
echo   2) Browse folder for [ifx-lib] -> select %CD%\ifx-lib
echo ==============================================================
pause
