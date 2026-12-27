<#
.SYNOPSIS
Builds the Android arm64-v8a and x86_64 APK for the current software-renderer
slice.

.DESCRIPTION
Builds libSDL2.so from the sdl2-sys crate's bundled SDL2 source, builds
libinf_game.so (the port plus its SDL_main entry) for each selected Android
ABI, and packages android/ (launcher, GameActivity, SDL's Java classes and the
app icon) into a debug-signed APK.

Tools are found from the usual environment (ANDROID_HOME / ANDROID_SDK_ROOT,
ANDROID_NDK_HOME / ANDROID_NDK_ROOT, JAVA_HOME, PATH) unless overridden by the
parameters below. Pass -Toolchain for a rustup toolchain name when the default
one is too old for the workspace's locked dependencies.

The default Profile is ship (fat LTO, one codegen unit). Pass -PgoUseDir with
<abi>.profdata files merged from an instrumented -PgoGenerate build to compile
the released libraries with profile-guided optimisation. -PgoGenerate takes
the device directory the instrumented runtime writes its profile beneath and
stages a debuggable training copy of android/ that sets LLVM_PROFILE_FILE to
a continuous %c profile there.

.EXAMPLE
./scripts/build-android.ps1 -Toolchain 1.98.1-x86_64-pc-windows-msvc

.EXAMPLE
./scripts/build-android.ps1 -Toolchain 1.98.1-x86_64-pc-windows-msvc -Install -Device 192.168.1.50:5555
#>
param(
    [string]$SdkPath = "",
    [string]$NdkPath = "",
    [string]$Platform = "",
    [string]$BuildTools = "",
    [string]$ApiLevel = "24",
    [string]$Toolchain = "",
    [string[]]$Abis = @("arm64-v8a", "x86_64"),
    [ValidateSet("release", "ship")]
    [string]$Profile = "ship",
    [string]$PgoUseDir = "",
    [string]$PgoGenerate = "",
    [string]$OutDir = "",
    [string]$Cargo = "cargo",
    [string]$Cmake = "",
    [string]$Ninja = "",
    [string]$Adb = "",
    [switch]$RebuildSdl,
    [switch]$SkipRust,
    [switch]$Install,
    [string]$Device = ""
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$isWindows = ($env:OS -eq 'Windows_NT')

function Stop-Build([string]$message) {
    Write-Error $message
    exit 1
}

function Step([string]$message) {
    Write-Host "==> $message"
}

function Find-Tool([string]$directory, [string]$name) {
    $names = if ($isWindows) {
        @("$name.exe", "$name.bat", "$name.cmd", $name)
    } else {
        @($name)
    }
    foreach ($candidate in $names) {
        $path = Join-Path $directory $candidate
        if (Test-Path -LiteralPath $path) {
            return $path
        }
    }
    return $null
}

function Find-OnPath([string]$name) {
    $command = Get-Command $name -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($command) { return $command.Source }
    return $null
}

if (-not $OutDir) { $OutDir = Join-Path $root '.tmp\android' }
$OutDir = [System.IO.Path]::GetFullPath($OutDir)
$apkBuild = Join-Path $OutDir 'apkbuild'
$targetDir = Join-Path $OutDir 'target'
$appDir = Join-Path $root 'android'
$abiTargets = @{
    'arm64-v8a' = @{ Triple = 'aarch64-linux-android'; Clang = 'aarch64-linux-android' }
    'x86_64' = @{ Triple = 'x86_64-linux-android'; Clang = 'x86_64-linux-android' }
}
foreach ($abi in $Abis) {
    if (-not $abiTargets.ContainsKey($abi)) {
        Stop-Build "Unsupported Android ABI '$abi'. Supported: $($abiTargets.Keys -join ', ')."
    }
}
if ($PgoUseDir -and $PgoGenerate) {
    Stop-Build "Pass either -PgoUseDir or -PgoGenerate, not both."
}
if ($PgoUseDir) { $PgoUseDir = [System.IO.Path]::GetFullPath($PgoUseDir) }
if ($PgoGenerate) {
    $profileDir = $PgoGenerate.TrimEnd('/')
    if (-not $profileDir) {
        Stop-Build "-PgoGenerate needs the device profile directory, e.g. /data/user/0/org.openinfestation.port/files/pgo."
    }
    $appDir = Join-Path $OutDir 'pgo-app'
    if (Test-Path -LiteralPath $appDir) { Remove-Item -LiteralPath $appDir -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'android') -Destination $appDir -Recurse -Force
    $manifestPath = Join-Path $appDir 'AndroidManifest.xml'
    $manifestText = [System.IO.File]::ReadAllText($manifestPath)
    if ($manifestText -notmatch 'android:debuggable=') {
        $manifestText = $manifestText.Replace('<application', "<application`n        android:debuggable=`"true`"")
    }
    [System.IO.File]::WriteAllText($manifestPath, $manifestText)
    $launcherPath = Join-Path $appDir 'src\org\openinfestation\port\LauncherActivity.java'
    $launcherText = [System.IO.File]::ReadAllText($launcherPath)
    $anchor = '        System.loadLibrary("SDL2");'
    if (-not $launcherText.Contains($anchor)) {
        Stop-Build "Could not find LauncherActivity's library load for the PGO training app."
    }
    $dirJava = $profileDir.Replace('\', '\\').Replace('"', '\"')
    $fileJava = "$profileDir/prof_%p_%c.profraw".Replace('\', '\\').Replace('"', '\"')
    $snippet = @(
        '        try {',
        "            new java.io.File(`"$dirJava`").mkdirs();",
        '            android.system.Os.setenv("LLVM_PROFILE_FILE",',
        "                    `"$fileJava`", true);",
        '        } catch (Throwable ignored) {',
        '        }',
        $anchor
    ) -join "`n"
    [System.IO.File]::WriteAllText($launcherPath, $launcherText.Replace($anchor, $snippet))
}

# --- Android SDK -----------------------------------------------------------
if (-not $SdkPath) { $SdkPath = $env:ANDROID_HOME }
if (-not $SdkPath) { $SdkPath = $env:ANDROID_SDK_ROOT }
if (-not $SdkPath -and $env:LOCALAPPDATA) {
    $candidate = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
    if (Test-Path -LiteralPath $candidate) { $SdkPath = $candidate }
}
if (-not (Test-Path -LiteralPath $SdkPath)) {
    Stop-Build "Android SDK not found. Set ANDROID_HOME or pass -SdkPath."
}
$SdkPath = [System.IO.Path]::GetFullPath($SdkPath)

$buildToolsRoot = Join-Path $SdkPath 'build-tools'
if ($BuildTools) {
    $buildToolsDir = Join-Path $buildToolsRoot $BuildTools
} else {
    $buildToolsDir = Get-ChildItem -LiteralPath $buildToolsRoot -Directory -ErrorAction SilentlyContinue |
        Where-Object { Find-Tool $_.FullName 'aapt2' } |
        Sort-Object Name -Descending |
        Select-Object -First 1 -ExpandProperty FullName
}
if (-not $buildToolsDir -or -not (Test-Path -LiteralPath $buildToolsDir)) {
    Stop-Build "Android build-tools not found under $buildToolsRoot. Install build-tools (36.x) or pass -BuildTools."
}
$aapt2 = Find-Tool $buildToolsDir 'aapt2'
$zipalign = Find-Tool $buildToolsDir 'zipalign'
$d8 = Find-Tool $buildToolsDir 'd8'
$apksigner = Find-Tool $buildToolsDir 'apksigner'
foreach ($tool in @($aapt2, $zipalign, $d8, $apksigner)) {
    if (-not $tool) { Stop-Build "A required build-tool is missing from $buildToolsDir." }
}

if ($Platform) {
    $platformDir = Join-Path (Join-Path $SdkPath 'platforms') $Platform
} else {
    $platformDir = Get-ChildItem -LiteralPath (Join-Path $SdkPath 'platforms') -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^android-\d+$' } |
        Sort-Object { [int]($_.Name -replace '^android-', '') } -Descending |
        Select-Object -First 1 -ExpandProperty FullName
}
$androidJar = if ($platformDir) { Join-Path $platformDir 'android.jar' } else { $null }
if (-not $androidJar -or -not (Test-Path -LiteralPath $androidJar)) {
    Stop-Build "Android platform android.jar not found. Install platform 36 via sdkmanager."
}

# --- Android NDK -----------------------------------------------------------
if (-not $NdkPath) { $NdkPath = $env:ANDROID_NDK_HOME }
if (-not $NdkPath) { $NdkPath = $env:ANDROID_NDK_ROOT }
if (-not $NdkPath) {
    $ndkRoot = Join-Path $SdkPath 'ndk'
    if (Test-Path -LiteralPath $ndkRoot) {
        $NdkPath = Get-ChildItem -LiteralPath $ndkRoot -Directory |
            Sort-Object Name -Descending |
            Select-Object -First 1 -ExpandProperty FullName
    }
}
if (-not $NdkPath -or -not (Test-Path -LiteralPath $NdkPath)) {
    Stop-Build "Android NDK not found. Set ANDROID_NDK_HOME or pass -NdkPath."
}
$NdkPath = [System.IO.Path]::GetFullPath($NdkPath)
$ndkPrebuiltRoot = Join-Path $NdkPath 'toolchains\llvm\prebuilt'
$ndkPrebuilt = Get-ChildItem -LiteralPath $ndkPrebuiltRoot -Directory -ErrorAction SilentlyContinue |
    Select-Object -First 1 -ExpandProperty FullName
if (-not $ndkPrebuilt) { Stop-Build "NDK LLVM prebuilt toolchain not found under $ndkPrebuiltRoot." }
$ndkBin = Join-Path $ndkPrebuilt 'bin'
$ar = Find-Tool $ndkBin 'llvm-ar'
if (-not $ar) {
    Stop-Build "NDK llvm-ar not found under $ndkBin."
}
$linkers = @{}
foreach ($abi in $Abis) {
    $linker = Find-Tool $ndkBin "$($abiTargets[$abi].Clang)$ApiLevel-clang"
    if (-not $linker) {
        Stop-Build "NDK linker for $abi (API $ApiLevel) not found under $ndkBin."
    }
    $linkers[$abi] = $linker
}
$toolchainFile = Join-Path $NdkPath 'build\cmake\android.toolchain.cmake'
if (-not (Test-Path -LiteralPath $toolchainFile)) {
    Stop-Build "NDK CMake toolchain file missing: $toolchainFile"
}

# --- JDK -------------------------------------------------------------------
$java = if ($env:JAVA_HOME) { Find-Tool (Join-Path $env:JAVA_HOME 'bin') 'java' } else { Find-OnPath 'java' }
$javac = if ($env:JAVA_HOME) { Find-Tool (Join-Path $env:JAVA_HOME 'bin') 'javac' } else { Find-OnPath 'javac' }
$jar = if ($env:JAVA_HOME) { Find-Tool (Join-Path $env:JAVA_HOME 'bin') 'jar' } else { Find-OnPath 'jar' }
$keytool = if ($env:JAVA_HOME) { Find-Tool (Join-Path $env:JAVA_HOME 'bin') 'keytool' } else { Find-OnPath 'keytool' }
foreach ($tool in @($java, $javac, $jar, $keytool)) {
    if (-not $tool) { Stop-Build "JDK 11+ tools (java, javac, jar, keytool) not found. Set JAVA_HOME or add them to PATH." }
}

New-Item -ItemType Directory -Force -Path $OutDir, $apkBuild | Out-Null

# --- SDL2 shared library ---------------------------------------------------
$sdlBuilds = @{}
$sdlLibs = @{}
$sdlSource = $null
$sdlVersion = $null
$sdlReady = $false
foreach ($abi in $Abis) {
    $sdlBuild = Join-Path $OutDir "sdl2-build\$abi"
    $sdlBuilds[$abi] = $sdlBuild
    $sdlLib = Join-Path $sdlBuild 'libSDL2.so'
    $sdlLibs[$abi] = $sdlLib
    if (-not ($RebuildSdl -or -not (Test-Path -LiteralPath $sdlLib))) {
        continue
    }
    if (-not $sdlReady) {
        if (-not $Cmake) {
            $sdkCmake = Get-ChildItem -LiteralPath (Join-Path $SdkPath 'cmake') -Directory -ErrorAction SilentlyContinue |
                Where-Object { Find-Tool (Join-Path $_.FullName 'bin') 'cmake' } |
                Sort-Object Name -Descending |
                Select-Object -First 1 -ExpandProperty FullName
            if ($sdkCmake) { $Cmake = Find-Tool (Join-Path $sdkCmake 'bin') 'cmake' }
            if (-not $Cmake) { $Cmake = Find-OnPath 'cmake' }
        }
        if (-not $Cmake) {
            Stop-Build "CMake not found in the SDK or PATH. Install SDK CMake (sdkmanager cmake;3.22.1) or pass -Cmake."
        }
        $cmakeDir = Split-Path -Parent $Cmake
        if (-not $Ninja) {
            $Ninja = Find-Tool $cmakeDir 'ninja'
            if (-not $Ninja) { $Ninja = Find-OnPath 'ninja' }
        }
        if (-not $Ninja) { Stop-Build "ninja not found next to CMake or on PATH. Pass -Ninja." }

        # The version comes from Cargo.lock so the built SDL matches sdl2-sys.
        $lockLines = Get-Content (Join-Path $root 'Cargo.lock')
        for ($i = 0; $i -lt $lockLines.Count - 1; $i++) {
            if ($lockLines[$i] -eq 'name = "sdl2-sys"') {
                if ($lockLines[$i + 1] -match '^version = "([^"]+)"') {
                    $sdlVersion = $Matches[1]
                }
                break
            }
        }
        if (-not $sdlVersion) { Stop-Build "Could not read the sdl2-sys version from Cargo.lock." }

        $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
        $cargoPrefix = @()
        if ($Toolchain) { $cargoPrefix = @("+$Toolchain") }
        $registrySrc = Join-Path $cargoHome 'registry\src'
        if (Test-Path -LiteralPath $registrySrc) {
            foreach ($registry in Get-ChildItem -LiteralPath $registrySrc -Directory) {
                $candidate = Join-Path $registry.FullName "sdl2-sys-$sdlVersion\SDL"
                if (Test-Path -LiteralPath $candidate) { $sdlSource = $candidate; break }
            }
        }
        if (-not $sdlSource) {
            $crate = $null
            $registryCache = Join-Path $cargoHome 'registry\cache'
            if (Test-Path -LiteralPath $registryCache) {
                $crate = Get-ChildItem -LiteralPath $registryCache -Recurse -Filter "sdl2-sys-$sdlVersion.crate" -ErrorAction SilentlyContinue |
                    Select-Object -First 1
            }
            if (-not $crate) {
                Step "Fetching crates so sdl2-sys's SDL source is available"
                & $Cargo @cargoPrefix fetch --locked --manifest-path (Join-Path $root 'Cargo.toml')
                if ($LASTEXITCODE -ne 0) { Stop-Build "cargo fetch failed." }
                if (Test-Path -LiteralPath $registrySrc) {
                    foreach ($registry in Get-ChildItem -LiteralPath $registrySrc -Directory) {
                        $candidate = Join-Path $registry.FullName "sdl2-sys-$sdlVersion\SDL"
                        if (Test-Path -LiteralPath $candidate) { $sdlSource = $candidate; break }
                    }
                }
                if (-not $sdlSource -and (Test-Path -LiteralPath $registryCache)) {
                    $crate = Get-ChildItem -LiteralPath $registryCache -Recurse -Filter "sdl2-sys-$sdlVersion.crate" -ErrorAction SilentlyContinue |
                        Select-Object -First 1
                }
            }
            if (-not $sdlSource -and $crate) {
                $extract = Join-Path $OutDir 'sdl2-source'
                New-Item -ItemType Directory -Force -Path $extract | Out-Null
                & tar -xzf $crate.FullName -C $extract
                if ($LASTEXITCODE -ne 0) { Stop-Build "tar could not unpack $($crate.FullName)." }
                $sdlSource = Join-Path $extract "sdl2-sys-$sdlVersion\SDL"
            }
        }
        if (-not $sdlSource -or -not (Test-Path -LiteralPath $sdlSource)) {
            Stop-Build "SDL2 source (sdl2-sys $sdlVersion) not found in the cargo registry."
        }
        $sdlReady = $true
    }

    Step "Configuring SDL2 ($sdlVersion) for $abi API $ApiLevel"
    New-Item -ItemType Directory -Force -Path $sdlBuild | Out-Null
    & $Cmake -S $sdlSource -B $sdlBuild -G Ninja `
        "-DCMAKE_TOOLCHAIN_FILE=$toolchainFile" `
        "-DANDROID_ABI=$abi" `
        "-DANDROID_PLATFORM=android-$ApiLevel" `
        "-DSDL_SHARED=ON" `
        "-DSDL_STATIC=OFF" `
        "-DSDL_TEST=OFF" `
        "-DSDL_TESTS=OFF" `
        "-DCMAKE_BUILD_TYPE=Release" `
        "-DCMAKE_C_FLAGS=-D__ANDROID_VENDOR__" `
        "-DCMAKE_MAKE_PROGRAM=$Ninja"
    if ($LASTEXITCODE -ne 0) { Stop-Build "SDL2 CMake configure failed for $abi." }
    Step "Building libSDL2.so for $abi"
    & $Cmake --build $sdlBuild
    if ($LASTEXITCODE -ne 0) { Stop-Build "SDL2 build failed for $abi." }
    if (-not (Test-Path -LiteralPath $sdlLib)) {
        $found = Get-ChildItem -LiteralPath $sdlBuild -Recurse -Filter 'libSDL2.so' -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -notmatch 'CMakeFiles' } |
            Select-Object -First 1
        if (-not $found) { Stop-Build "libSDL2.so was not produced under $sdlBuild." }
        Copy-Item -LiteralPath $found.FullName -Destination $sdlLib -Force
    }
}

# --- libinf_game.so --------------------------------------------------------
$infLibs = @{}
$cargoPrefix = @()
if ($Toolchain) { $cargoPrefix = @("+$Toolchain") }
$env:ANDROID_NDK_HOME = $NdkPath
$env:ANDROID_NDK_ROOT = $NdkPath
$env:CARGO_TARGET_DIR = $targetDir
$savedRustFlags = $env:RUSTFLAGS
foreach ($abi in $Abis) {
    $triple = $abiTargets[$abi].Triple
    $infLib = Join-Path $targetDir "$triple\$Profile\libinf_game.so"
    $infLibs[$abi] = $infLib
    if ($SkipRust) {
        continue
    }
    $envPrefix = 'CARGO_TARGET_' + $triple.ToUpperInvariant().Replace('-', '_').Replace('.', '_')
    Set-Item -Path "Env:${envPrefix}_LINKER" -Value $linkers[$abi]
    Set-Item -Path "Env:${envPrefix}_AR" -Value $ar
    $flags = @()
    if ($savedRustFlags) { $flags += $savedRustFlags }
    $sdlBuild = $sdlBuilds[$abi]
    $nativeFlag = "-L native=$sdlBuild"
    if ($sdlBuild -match '\s') { $nativeFlag = "-L native=`"$sdlBuild`"" }
    $flags += $nativeFlag
    if ($PgoGenerate) {
        # Continuous mode (%c) syncs counters through mapped pages even when
        # Android kills the app; ELF needs runtime counter relocation so the
        # runtime can redirect the counters, and continuous mode has no value
        # profiling data, so disable value profiling on the training build.
        $flags += "-Cprofile-generate=$PgoGenerate"
        $flags += '-Cllvm-args=-runtime-counter-relocation'
        $flags += '-Cllvm-args=-disable-vp'
    }
    if ($PgoUseDir) {
        $pgoFile = Join-Path $PgoUseDir "$abi.profdata"
        if (-not (Test-Path -LiteralPath $pgoFile)) {
            Stop-Build "PGO profile not found for $abi at $pgoFile."
        }
        $pgoFlag = "-Cprofile-use=$pgoFile"
        if ($pgoFile -match '\s') { $pgoFlag = "-Cprofile-use=`"$pgoFile`"" }
        $flags += $pgoFlag
        # Continuous-mode training profiles carry no value-profile data.
        $flags += '-Cllvm-args=-disable-vp'
    }
    $env:RUSTFLAGS = $flags -join ' '
    $pgoLabel = if ($PgoGenerate) { ', pgo-generate' } elseif ($PgoUseDir) { ', pgo-use' } else { '' }
    Step "Building libinf_game.so ($triple, $Profile$pgoLabel)"
    & $Cargo @cargoPrefix build --manifest-path (Join-Path $root 'Cargo.toml') `
        -p inf-game --lib --target $triple --profile $Profile --locked
    if ($LASTEXITCODE -ne 0) { Stop-Build "Cargo Android build failed for $abi." }
}
$env:RUSTFLAGS = $savedRustFlags
foreach ($abi in $Abis) {
    if (-not (Test-Path -LiteralPath $infLibs[$abi])) {
        Stop-Build "libinf_game.so not found for $abi at $($infLibs[$abi])."
    }
}

# --- Resources and Java ----------------------------------------------------
$manifest = Join-Path $appDir 'AndroidManifest.xml'
$resDir = Join-Path $appDir 'res'
$baseApk = Join-Path $apkBuild 'base.apk'
$genDir = Join-Path $apkBuild 'gen'
New-Item -ItemType Directory -Force -Path $genDir | Out-Null

$aaptLink = @('link', '-o', $baseApk, '-I', $androidJar, '--manifest', $manifest,
    '--min-sdk-version', '24', '--target-sdk-version', '36', '--java', $genDir)
$assetsDir = Join-Path $appDir 'assets'
$stagedAssets = Join-Path $apkBuild 'assets'
if (Test-Path -LiteralPath $stagedAssets) {
    Remove-Item -LiteralPath $stagedAssets -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $stagedAssets | Out-Null
if (Test-Path -LiteralPath $assetsDir) {
    Copy-Item -Path (Join-Path $assetsDir '*') -Destination $stagedAssets -Recurse -Force
}
# The launcher banner flipbook is tracked with inf-game's branding data; the
# APK carries it as an asset so the Java launcher draws the same animation.
$brandingDir = Join-Path $root 'crates\inf-game\data\branding'
foreach ($brandingName in @('header-animation.json', 'infestation-header-animation.png')) {
    $brandingSource = Join-Path $brandingDir $brandingName
    if (-not (Test-Path -LiteralPath $brandingSource)) {
        Stop-Build "Launcher branding asset missing: $brandingSource"
    }
    Copy-Item -LiteralPath $brandingSource -Destination (Join-Path $stagedAssets $brandingName) -Force
}
$aaptLink += @('-A', $stagedAssets)
if (Test-Path -LiteralPath $resDir) {
    $resZip = Join-Path $apkBuild 'resources.zip'
    $resFlat = Join-Path $apkBuild 'res-flat'
    if (Test-Path -LiteralPath $resZip) { Remove-Item -LiteralPath $resZip -Force }
    if (Test-Path -LiteralPath $resFlat) { Remove-Item -LiteralPath $resFlat -Recurse -Force }
    Step "Compiling Android resources"
    & $aapt2 compile --dir $resDir -o $resZip
    if ($LASTEXITCODE -ne 0) { Stop-Build "aapt2 compile failed." }
    Expand-Archive -LiteralPath $resZip -DestinationPath $resFlat -Force
    $flatFiles = Get-ChildItem -LiteralPath $resFlat -Recurse -Filter '*.flat' | ForEach-Object { $_.FullName }
    $aaptLink += $flatFiles
}
Step "Linking Android manifest and resources"
& $aapt2 @aaptLink
if ($LASTEXITCODE -ne 0) { Stop-Build "aapt2 link failed." }

$classesDir = Join-Path $apkBuild 'classes'
$classesJar = Join-Path $apkBuild 'classes.jar'
$dexDir = Join-Path $apkBuild 'dex'
foreach ($dir in @($classesDir, $dexDir)) {
    if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
}
$sources = Get-ChildItem -LiteralPath (Join-Path $appDir 'src') -Recurse -Filter '*.java' | ForEach-Object { $_.FullName }
$sourcesFile = Join-Path $apkBuild 'sources.txt'
[System.IO.File]::WriteAllLines($sourcesFile, [string[]]$sources)
# RetroTouch ships as an AAR; javac and d8 take the classes.jar inside it.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$retroTouchAar = Join-Path $appDir 'libs\RetroTouch-1.0.0-beta.14.aar'
if (-not (Test-Path -LiteralPath $retroTouchAar)) {
    Stop-Build "RetroTouch AAR not found at $retroTouchAar."
}
$retroTouchJar = Join-Path $apkBuild 'retrotouch-classes.jar'
$retroTouchArchive = [System.IO.Compression.ZipFile]::OpenRead($retroTouchAar)
try {
    $retroTouchClasses = $retroTouchArchive.GetEntry('classes.jar')
    if (-not $retroTouchClasses) { Stop-Build "RetroTouch AAR has no classes.jar." }
    [System.IO.Compression.ZipFileExtensions]::ExtractToFile($retroTouchClasses, $retroTouchJar, $true)
} finally {
    $retroTouchArchive.Dispose()
}
Step "Compiling Java sources"
$javaClasspath = "$androidJar$([System.IO.Path]::PathSeparator)$retroTouchJar"
& $javac --release 11 -classpath $javaClasspath -d $classesDir "@$sourcesFile"
if ($LASTEXITCODE -ne 0) { Stop-Build "javac failed." }
& $jar cf $classesJar -C $classesDir .
if ($LASTEXITCODE -ne 0) { Stop-Build "jar failed." }
Step "Dexing classes"
& $d8 --release --min-api 24 --lib $androidJar --output $dexDir $classesJar $retroTouchJar
if ($LASTEXITCODE -ne 0) { Stop-Build "d8 failed." }
$dex = Join-Path $dexDir 'classes.dex'
if (-not (Test-Path -LiteralPath $dex)) { Stop-Build "d8 did not produce classes.dex." }

# --- Package, align and sign ----------------------------------------------
$unsignedApk = Join-Path $apkBuild 'unsigned.apk'
$alignedApk = Join-Path $apkBuild 'aligned.apk'
$outApk = Join-Path $apkBuild 'infestation-android.apk'
if (Test-Path -LiteralPath $unsignedApk) { Remove-Item -LiteralPath $unsignedApk -Force }
if (Test-Path -LiteralPath $alignedApk) { Remove-Item -LiteralPath $alignedApk -Force }
if (Test-Path -LiteralPath $outApk) { Remove-Item -LiteralPath $outApk -Force }

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$stage = Join-Path $apkBuild 'apk-stage'
if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
[System.IO.Compression.ZipFile]::ExtractToDirectory($baseApk, $stage)
Copy-Item -LiteralPath $dex -Destination (Join-Path $stage 'classes.dex') -Force
foreach ($abi in $Abis) {
    $stageLibs = Join-Path $stage "lib\$abi"
    New-Item -ItemType Directory -Force -Path $stageLibs | Out-Null
    Copy-Item -LiteralPath $sdlLibs[$abi] -Destination (Join-Path $stageLibs 'libSDL2.so') -Force
    Copy-Item -LiteralPath $infLibs[$abi] -Destination (Join-Path $stageLibs 'libinf_game.so') -Force
}
Step "Packaging APK (stored entries, so resources.arsc and libs are aligned)"
# `jar -0` keeps every entry uncompressed; Android requires resources.arsc
# (targetSdk 30+) and native libraries stored for direct loading.
& $jar cf0M $unsignedApk -C $stage .
if ($LASTEXITCODE -ne 0) { Stop-Build "jar failed while packaging the APK." }

& $zipalign -f 4 $unsignedApk $alignedApk
if ($LASTEXITCODE -ne 0) { Stop-Build "zipalign failed." }

$keystore = Join-Path $apkBuild 'debug.keystore'
if (-not (Test-Path -LiteralPath $keystore)) {
    Step "Generating debug keystore"
    & $keytool -genkeypair -keystore $keystore -storepass android -alias androiddebugkey `
        -keypass android -keyalg RSA -keysize 2048 -validity 10000 `
        -dname "CN=Android Debug,O=Android,C=US"
    if ($LASTEXITCODE -ne 0) { Stop-Build "keytool failed." }
}
Step "Signing APK"
& $apksigner sign --ks $keystore --ks-pass pass:android --key-pass pass:android `
    --out $outApk $alignedApk
if ($LASTEXITCODE -ne 0) { Stop-Build "apksigner failed." }

Write-Host "APK built: $outApk"

if ($Install) {
    if (-not $Adb) {
        $Adb = Find-OnPath 'adb'
        $adbCandidates = @(
            (Join-Path $SdkPath 'platform-tools\adb.exe'),
            (Join-Path $SdkPath 'platform-tools\adb'),
            (Join-Path ([System.IO.Path]::GetPathRoot($SdkPath)) 'platform-tools\adb.exe'),
            (Join-Path ([System.IO.Path]::GetPathRoot($SdkPath)) 'platform-tools\adb')
        )
        foreach ($candidate in $adbCandidates) {
            if (-not $Adb -and (Test-Path -LiteralPath $candidate)) { $Adb = $candidate }
        }
    }
    if (-not $Adb) { Stop-Build "adb not found; pass -Adb <path> or add it to PATH." }
    $adbArgs = @()
    if ($Device) { $adbArgs += @('-s', $Device) }
    & $Adb @adbArgs install -r $outApk
    if ($LASTEXITCODE -ne 0) { Stop-Build "adb install failed." }
}
