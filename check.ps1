$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
    cargo test
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }

    $hpfn = Join-Path $PSScriptRoot 'target/release/hpfn.exe'
    foreach ($id in '000000', '000500', '000999') {
        $source = "data/train/set_$id.json"
        $output = "results/p1/set_$id.json"
        & $hpfn solve $source -o $output
        if ($LASTEXITCODE -ne 0) { throw "Solve failed for $source" }
        & $hpfn validate $source $output --mode strict
        if ($LASTEXITCODE -ne 0) { throw "Strict validation failed for $source" }
    }
} finally {
    Pop-Location
}
