#Requires -Version 7.4
BeforeAll {
    Import-Module (Join-Path $PSScriptRoot 'RustoloniaHost.psm1') -Force
}

Describe 'Pinned Rustolonia release and host' {
    BeforeEach {
        $script:Revision = 'ed41f2cfd6c1a61b9b4602ac58db996953901bbc'
        $script:Version = '12.2.0'
        $script:Case = Join-Path $TestDrive ([guid]::NewGuid().ToString('N'))
        [void][IO.Directory]::CreateDirectory($script:Case)
        $script:Manifest = Join-Path $script:Case 'Cargo.toml'
        $script:Lock = Join-Path $script:Case 'Cargo.lock'
        $script:Registry = 'registry+https://github.com/rust-lang/crates.io-index'
        @(
            "rustolonia = { version = `"=$script:Version`", default-features = false }"
            "rustolonia-sys = { version = `"=$script:Version`", default-features = false }"
        ) | Set-Content -LiteralPath $script:Manifest
        @(
            '[[package]]'
            'name = "rustolonia"'
            'version = "12.2.0"'
            "source = `"$script:Registry`""
            "checksum = `"$('a' * 64)`""
            ''
            '[[package]]'
            'name = "rustolonia-sys"'
            'version = "12.2.0"'
            "source = `"$script:Registry`""
            "checksum = `"$('b' * 64)`""
        ) | Set-Content -LiteralPath $script:Lock

        # Published crate directories, as `cargo metadata` would report them.
        $script:Packages = foreach ($crate in 'rustolonia', 'rustolonia-sys') {
            $directory = Join-Path $script:Case "registry/$crate-$script:Version"
            [void][IO.Directory]::CreateDirectory($directory)
            @{ git = @{ sha1 = $script:Revision }; path_in_vcs = "rust/$crate" } | ConvertTo-Json |
                Set-Content -LiteralPath (Join-Path $directory '.cargo_vcs_info.json')
            [pscustomobject]@{
                name = $crate
                version = $script:Version
                source = $script:Registry
                manifest_path = Join-Path $directory 'Cargo.toml'
            }
        }
        Mock Get-JiffshotCargoPackages -ModuleName RustoloniaHost { $script:Packages }
    }

    It 'reads the exact source commit the pinned crates.io release was published from' {
        Get-JiffshotRustoloniaRevision -Manifest $script:Manifest | Should -BeExactly $script:Revision
        Get-JiffshotRustoloniaVersion -Manifest $script:Manifest | Should -BeExactly $script:Version
    }

    It 'rejects mismatched crate versions' {
        (Get-Content -LiteralPath $script:Manifest) -replace '^(rustolonia-sys.*)=12\.2\.0', '${1}=12.2.1' |
            Set-Content -LiteralPath $script:Manifest
        { Get-JiffshotRustoloniaVersion -Manifest $script:Manifest } | Should -Throw '*same release version*'
    }

    It 'rejects a <Case> requirement' -ForEach @(
        @{ Case = 'caret'; Line = 'rustolonia = { version = "12.2.0", default-features = false }' }
        @{ Case = 'git'; Line = 'rustolonia = { git = "https://github.com/Devolutions/rustolonia", tag = "v12.2.0" }' }
        @{ Case = 'path'; Line = 'rustolonia = { version = "=12.2.0", path = "../rustolonia/rust/rustolonia" }' }
    ) {
        (Get-Content -LiteralPath $script:Manifest) -replace '^rustolonia = .*$', $Line |
            Set-Content -LiteralPath $script:Manifest
        { Get-JiffshotRustoloniaVersion -Manifest $script:Manifest } | Should -Throw '*exact crates.io release*'
    }

    It 'rejects a lockfile that resolves <Case>' -ForEach @(
        @{ Case = 'another version'; From = 'version = "12.2.0"'; To = 'version = "12.1.9"' }
        @{ Case = 'a git source'; From = 'source = "registry+https://github.com/rust-lang/crates.io-index"'
           To = 'source = "git+https://github.com/Devolutions/rustolonia?tag=v12.2.0#ed41f2cfd6c1a61b9b4602ac58db996953901bbc"' }
    ) {
        (Get-Content -LiteralPath $script:Lock -Raw).Replace($From, $To) | Set-Content -LiteralPath $script:Lock
        { Get-JiffshotRustoloniaVersion -Manifest $script:Manifest } | Should -Throw '*does not resolve*'
    }

    It 'rejects crates published from different source revisions' {
        @{ git = @{ sha1 = '941feb8799e1bcfb7d70b92e1395ef2311df0136' } } | ConvertTo-Json |
            Set-Content -LiteralPath (Join-Path $script:Case "registry/rustolonia-sys-$script:Version/.cargo_vcs_info.json")
        { Get-JiffshotRustoloniaRevision -Manifest $script:Manifest } | Should -Throw '*same source revision*'
    }

    It 'rejects a crate published without its source revision' {
        # Dotfiles are hidden on macOS and Linux, so removing one needs -Force.
        Remove-Item -LiteralPath (Join-Path $script:Case "registry/rustolonia-$script:Version/.cargo_vcs_info.json") -Force
        { Get-JiffshotRustoloniaRevision -Manifest $script:Manifest } | Should -Throw '*without its source revision*'
    }

    It 'rejects a crate that Cargo does not resolve from crates.io' {
        $script:Packages[0].source = 'git+https://github.com/Devolutions/rustolonia?tag=v12.2.0#ed41f2cf'
        { Get-JiffshotRustoloniaRevision -Manifest $script:Manifest } | Should -Throw '*from crates.io*'
    }

    Context 'release asset downloads' {
        BeforeEach {
            $script:Uris = [System.Collections.Generic.List[uri]]::new()
            $script:Download = Join-Path $script:Case 'asset'
            Mock Start-Sleep {} -ModuleName RustoloniaHost
        }

        It 'retries an expired redirect with a fresh cache key and saves the asset' {
            Mock Invoke-WebRequest -ModuleName RustoloniaHost {
                $script:Uris.Add($Uri)
                if ($script:Uris.Count -eq 1) {
                    $status = [System.Enum]::ToObject([System.Net.HttpStatusCode], 618)
                    $response = [System.Net.Http.HttpResponseMessage]::new($status)
                    throw [Microsoft.PowerShell.Commands.HttpResponseException]::new('jwt expired', $response)
                }
                [IO.File]::WriteAllText($OutFile, 'downloaded')
            }

            Save-JiffshotRustoloniaAsset -Uri 'https://example.test/asset?existing=1' -Destination $script:Download

            Get-Content -LiteralPath $script:Download -Raw | Should -BeExactly 'downloaded'
            $script:Uris.Count | Should -Be 2
            $script:Uris[0].Query | Should -Match '^\?existing=1&jiffshot_download=[a-f0-9]{32}$'
            $script:Uris[1].Query | Should -Match '^\?existing=1&jiffshot_download=[a-f0-9]{32}$'
            $script:Uris[0].Query | Should -Not -BeExactly $script:Uris[1].Query
            Should -Invoke Start-Sleep -ModuleName RustoloniaHost -Times 1 -Exactly
        }

        It 'retries transient network failures but eventually reports the error' {
            Mock Invoke-WebRequest -ModuleName RustoloniaHost {
                $script:Uris.Add($Uri)
                throw [System.Net.Http.HttpRequestException]::new('connection failed')
            }

            { Save-JiffshotRustoloniaAsset -Uri 'https://example.test/asset' -Destination $script:Download } |
                Should -Throw '*connection failed*'
            $script:Uris.Count | Should -Be 3
            @($script:Uris | Select-Object -ExpandProperty Query -Unique).Count | Should -Be 3
            Should -Invoke Start-Sleep -ModuleName RustoloniaHost -Times 2 -Exactly
        }

        It 'retries transient HTTP <Case> errors' -ForEach @(
            @{ Case = 'timeout'; Status = 408 }
            @{ Case = 'rate-limit'; Status = 429 }
            @{ Case = 'server'; Status = 503 }
        ) {
            Mock Invoke-WebRequest -ModuleName RustoloniaHost {
                $script:Uris.Add($Uri)
                if ($script:Uris.Count -eq 1) {
                    $response = [System.Net.Http.HttpResponseMessage]::new(
                        [System.Enum]::ToObject([System.Net.HttpStatusCode], $Status)
                    )
                    throw [Microsoft.PowerShell.Commands.HttpResponseException]::new('transient error', $response)
                }
                [IO.File]::WriteAllText($OutFile, 'downloaded')
            }

            Save-JiffshotRustoloniaAsset -Uri 'https://example.test/asset' -Destination $script:Download

            Get-Content -LiteralPath $script:Download -Raw | Should -BeExactly 'downloaded'
            $script:Uris.Count | Should -Be 2
        }

        It 'does not retry a permanent HTTP error' {
            Mock Invoke-WebRequest -ModuleName RustoloniaHost {
                $response = [System.Net.Http.HttpResponseMessage]::new([System.Net.HttpStatusCode]404)
                throw [Microsoft.PowerShell.Commands.HttpResponseException]::new('not found', $response)
            }

            { Save-JiffshotRustoloniaAsset -Uri 'https://example.test/asset' -Destination $script:Download } |
                Should -Throw '*not found*'
            Should -Invoke Invoke-WebRequest -ModuleName RustoloniaHost -Times 1 -Exactly
            Should -Invoke Start-Sleep -ModuleName RustoloniaHost -Times 0 -Exactly
        }
    }

    Context 'archive staging' {
        BeforeEach {
            $script:Bundle = Join-Path $script:Case 'bundle'
            [void][IO.Directory]::CreateDirectory($script:Bundle)
            @{
                version = $script:Version
                sourceRevision = '48e7c513bcc3e85c00aa4a16470bb6390a116d56'
                abiFingerprint = '745f61b346977c8c4618fb8e32fc41cbfb80f764b8bd1a7506763072b43e554f'
                rid = 'osx-arm64'
                linkage = 'Static'
            } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $script:Bundle 'host-manifest.json')
            $script:Archive = Join-Path $script:Case 'host.tar.gz'
            & tar -czf $script:Archive -C $script:Bundle host-manifest.json
            if ($LASTEXITCODE -ne 0) { throw 'Cannot create test host archive' }
            "$((Get-FileHash $script:Archive -Algorithm SHA256).Hash.ToLowerInvariant())  host.tar.gz" |
                Set-Content -LiteralPath "$script:Archive.sha256"
            $script:Destination = Join-Path $script:Case 'staged'
        }

        It 'verifies and stages the exact release, RID, linkage and ABI metadata' {
            Expand-JiffshotRustoloniaHost -Archive $script:Archive -Destination $script:Destination `
                -Version $script:Version -Rid osx-arm64 -Linkage Static
            Test-Path (Join-Path $script:Destination 'host-manifest.json') | Should -BeTrue
        }

        It 'rejects a mismatched <Field> even when the archive checksum is valid' -ForEach @(
            @{ Field = 'Version'; Version = '12.2.1'; Rid = 'osx-arm64'; Linkage = 'Static'; Abi = '745f61b346977c8c4618fb8e32fc41cbfb80f764b8bd1a7506763072b43e554f' }
            @{ Field = 'Rid'; Version = '12.2.0'; Rid = 'osx-x64'; Linkage = 'Static'; Abi = '745f61b346977c8c4618fb8e32fc41cbfb80f764b8bd1a7506763072b43e554f' }
            @{ Field = 'Linkage'; Version = '12.2.0'; Rid = 'osx-arm64'; Linkage = 'Shared'; Abi = '745f61b346977c8c4618fb8e32fc41cbfb80f764b8bd1a7506763072b43e554f' }
            @{ Field = 'ABI'; Version = '12.2.0'; Rid = 'osx-arm64'; Linkage = 'Static'; Abi = 'not-a-fingerprint' }
        ) {
            if ($Field -eq 'ABI') {
                (Get-Content -LiteralPath (Join-Path $script:Bundle 'host-manifest.json') -Raw).Replace(
                    '745f61b346977c8c4618fb8e32fc41cbfb80f764b8bd1a7506763072b43e554f', $Abi
                ) | Set-Content -LiteralPath (Join-Path $script:Bundle 'host-manifest.json')
                & tar -czf $script:Archive -C $script:Bundle host-manifest.json
                "$((Get-FileHash $script:Archive -Algorithm SHA256).Hash.ToLowerInvariant())  host.tar.gz" |
                    Set-Content -LiteralPath "$script:Archive.sha256"
            }
            { Expand-JiffshotRustoloniaHost -Archive $script:Archive -Destination $script:Destination `
                -Version $Version -Rid $Rid -Linkage $Linkage } | Should -Throw '*manifest is invalid*'
        }

        It 'rejects corrupt output before extracting it' {
            'tampered' | Add-Content -LiteralPath $script:Archive
            { Expand-JiffshotRustoloniaHost -Archive $script:Archive -Destination $script:Destination `
                -Version $script:Version -Rid osx-arm64 -Linkage Static } | Should -Throw '*checksum mismatch*'
            Test-Path $script:Destination | Should -BeFalse
        }

        It 'refuses a stale staging directory instead of mixing companions' {
            [void][IO.Directory]::CreateDirectory($script:Destination)
            { Expand-JiffshotRustoloniaHost -Archive $script:Archive -Destination $script:Destination `
                -Version $script:Version -Rid osx-arm64 -Linkage Static } | Should -Throw '*already exists*'
        }
    }
}
