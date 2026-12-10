@echo off
setlocal
set VER=0.15.1
echo ==========================================================
echo  SolidCraft KS/JIS IFX Plugin Dual Build (v%VER% KO + EN)
echo ==========================================================

echo [1/6] Building Korean WASM (default)...
cargo build --release --target wasm32-unknown-unknown
if errorlevel 1 (
    echo [ERROR] Korean cargo build failed. Check rustup target add wasm32-unknown-unknown.
    pause
    exit /b 1
)

echo [2/6] Converting Korean WASM component (fastener.wasm)...
wasm-tools component new target\wasm32-unknown-unknown\release\ks_jis_ifx.wasm -o fastener.wasm
if errorlevel 1 (
    echo [ERROR] wasm-tools failed for Korean build. Check cargo install wasm-tools.
    pause
    exit /b 1
)
wasm-tools component wit fastener.wasm | findstr /i "wasi:" >nul
if not errorlevel 1 (
    echo [WARN] WASI imports detected in fastener.wasm.
) else (
    echo [OK] No WASI imports found in fastener.wasm.
)

echo [3/6] Building English WASM (--features en)...
cargo build --release --target wasm32-unknown-unknown --features en
if errorlevel 1 (
    echo [ERROR] English cargo build failed.
    pause
    exit /b 1
)

echo [4/6] Converting English WASM component (fastener-en.wasm)...
wasm-tools component new target\wasm32-unknown-unknown\release\ks_jis_ifx.wasm -o fastener-en.wasm
if errorlevel 1 (
    echo [ERROR] wasm-tools failed for English build. Check cargo install wasm-tools.
    pause
    exit /b 1
)
wasm-tools component wit fastener-en.wasm | findstr /i "wasi:" >nul
if not errorlevel 1 (
    echo [WARN] WASI imports detected in fastener-en.wasm.
) else (
    echo [OK] No WASI imports found in fastener-en.wasm.
)

echo [5/6] Packaging Korean install ZIP (ks-jis-ifx-v%VER%-ko-install.zip)...
if exist ks-jis-ifx-v%VER%-ko-install.zip del ks-jis-ifx-v%VER%-ko-install.zip
python -c "import os, json, zipfile; fp=open('plugin.json',encoding='utf-8'); m=json.dumps(json.load(fp),ensure_ascii=False,separators=(',',':')); fp.close(); z=zipfile.ZipFile('ks-jis-ifx-v%VER%-ko-install.zip','w',zipfile.ZIP_DEFLATED); z.writestr('ks-jis-ifx/plugin.json',m.encode('utf-8')); z.write('fastener.wasm','ks-jis-ifx/fastener.wasm'); z.write('layouts/ifx-bom.json','ks-jis-ifx/layouts/ifx-bom.json'); [z.write(os.path.join('icons',f),'ks-jis-ifx/icons/'+f) for f in sorted(os.listdir('icons')) if f.endswith('.svg')]; z.close(); print('Created: ks-jis-ifx-v%VER%-ko-install.zip (manifest:',len(m.encode('utf-8')),'B)')"
if errorlevel 1 (
    echo [ERROR] Korean ZIP packaging failed.
    pause
    exit /b 1
)

echo [6/6] Packaging English install ZIP (ks-jis-ifx-v%VER%-en-install.zip)...
if exist ks-jis-ifx-v%VER%-en-install.zip del ks-jis-ifx-v%VER%-en-install.zip
python -c "import os, json, zipfile; fp=open('plugin.en.json',encoding='utf-8'); m=json.dumps(json.load(fp),ensure_ascii=False,separators=(',',':')); fp.close(); z=zipfile.ZipFile('ks-jis-ifx-v%VER%-en-install.zip','w',zipfile.ZIP_DEFLATED); z.writestr('ks-jis-ifx/plugin.json',m.encode('utf-8')); z.write('fastener-en.wasm','ks-jis-ifx/fastener.wasm'); z.write('layouts/ifx-bom-en.json','ks-jis-ifx/layouts/ifx-bom.json'); [z.write(os.path.join('icons',f),'ks-jis-ifx/icons/'+f) for f in sorted(os.listdir('icons')) if f.endswith('.svg')]; z.close(); print('Created: ks-jis-ifx-v%VER%-en-install.zip (manifest:',len(m.encode('utf-8')),'B)')"
if errorlevel 1 (
    echo [ERROR] English ZIP packaging failed.
    pause
    exit /b 1
)

echo.
echo ==========================================================
echo  DONE! Generated 2 install packages:
echo   - Korean : ks-jis-ifx-v%VER%-ko-install.zip
echo   - English: ks-jis-ifx-v%VER%-en-install.zip
echo ==========================================================
pause
