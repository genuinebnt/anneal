# Putting a challenge from the guide on a machine that already exists.

# Sites where the challenge is played in the browser or over SSH, so there is nothing to put on a machine.
$script:PlayedOnline = 'pwn.college', 'cryptohack.org', 'portswigger.net', 'microcorruption.com', 'sadservers.com', 'overthewire.org', 'pwnable.kr', 'pwnable.tw', 'play.picoctf.org'

function Get-Challenge([string]$Id) {
    $catalog = Read-LabJson 'catalog.json'
    $entry = $catalog.steps.$Id
    if (-not $entry) {
        $near = @($catalog.steps.PSObject.Properties | Where-Object { $_.Name -like "*$Id*" -or $_.Value.title -like "*$Id*" } | Select-Object -First 8)
        $text = if ($near) { "`nDid you mean:`n" + (($near | ForEach-Object { "  $($_.Name)  $($_.Value.title)" }) -join "`n") } else { '' }
        throw "No step called '$Id' in the guide.$text"
    }
    return $entry
}

# Decides how a challenge can be fetched from its own link.
function Get-Source($Entry) {
    if ($Entry.own) { return [pscustomobject]@{ Kind = 'own' } }
    $url = "$($Entry.url)"
    if (-not $url) { return [pscustomobject]@{ Kind = 'none' } }
    $uri = [uri]$url
    $site = $uri.Host -replace '^www\.', ''
    if ($site -eq 'github.com') {
        $parts = @($uri.AbsolutePath.Trim('/') -split '/' | ForEach-Object { [uri]::UnescapeDataString($_) })
        $repo = if ($parts.Count -ge 2) { "$($parts[0])/$($parts[1])" } else { '' }
        if ($parts.Count -gt 4 -and $parts[2] -eq 'tree') {
            return [pscustomobject]@{ Kind = 'git'; Repo = $repo; Ref = $parts[3]; Path = ($parts[4..($parts.Count - 1)] -join '/') }
        }
        if ($parts.Count -eq 2) { return [pscustomobject]@{ Kind = 'git'; Repo = $repo; Ref = 'HEAD'; Path = '' } }
        if ($parts.Count -gt 4 -and $parts[2] -eq 'releases' -and $parts[3] -eq 'download') { return [pscustomobject]@{ Kind = 'file'; Url = $url } }
    }
    if ($uri.AbsolutePath -match '\.(zip|7z|tar|tgz|gz|xz|rar|exe|elf|bin|pcap|pcapng)$') { return [pscustomobject]@{ Kind = 'file'; Url = $url } }
    if ($script:PlayedOnline | Where-Object { $site -eq $_ -or $site -like "*.$_" }) { return [pscustomobject]@{ Kind = 'online'; Url = $url } }
    return [pscustomobject]@{ Kind = 'page'; Url = $url }
}

# The machines that suit a challenge, best first.
function Select-Machine($Entry, [string]$On) {
    $machines = @((Get-LabState).machines)
    $malware = $Entry.platform -eq 'mal'
    if ($On) {
        $machine = Get-Machine $On
        if ($malware -and -not $machine.sealed) {
            throw "This step has live malware or may have it, and $On is not sealed. Use win-mal, or seal a machine first: .\lab seal <name>"
        }
        return $machine
    }
    if ($malware) {
        $sealed = @($machines | Where-Object { $_.sealed -and $_.os -ne 'linux' })
        if (-not $sealed) { throw "This step has live malware or may have it, so it only goes on a sealed Windows machine, and you have none yet. Make one: .\lab new malware" }
        return $sealed[0]
    }
    $open = @($machines | Where-Object { -not $_.sealed })
    $order = if ($Entry.on) { @($Entry.on) } else {
        switch ($Entry.platform) {
            { $_ -in 'win', 'winold' } { 'win10', 'win11', 'win7', 'xp' }
            'winkern' { 'win-target', 'win10', 'win11', 'win7' }
            'web' { 'kali', 'linux' }
            default { 'linux', 'kali', 'win10', 'win11' }
        }
    }
    foreach ($want in $order) {
        # By name first, then by system. The kernel target is only ever chosen by name, so nothing else lands on it.
        $hit = @($open | Where-Object { $_.name -eq $want }) + @($open | Where-Object { $_.os -eq $want -and $_.name -ne 'win-target' -and ($want -ne 'linux' -or $_.kind -ne 'kali') })
        if ($hit) { return $hit[0] }
    }
    throw "None of your machines suits this step. It wants one of: $($order -join ', '). '.\lab list' shows what you have."
}

# Folders that authors use for what the player is given. Everything around them (server, source, solution) spoils the challenge.
$script:GivenFolders = 'attachments', 'attachment', 'handout', 'handouts', 'public', 'dist', 'given', 'player', 'release', 'downloads'
$script:SpoilerNames = '^(sol|sols|solve|solves|solver|solution|solutions|writeup|writeups|write-up|exploit|exp|flag|healthcheck|readme|metadata|challenge|chall|test|tests)([._-].*)?$'

# Splits a challenge folder into what the player may see and the rest, which goes into spoilers.zip.
function Split-Spoilers([string]$From, [string]$To) {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $To
    New-Item -ItemType Directory -Force $To | Out-Null
    $root = (Resolve-Path $From).ProviderPath.TrimEnd('\', '/')
    $files = @(Get-ChildItem -Recurse -File -Force $root | Where-Object { $_.FullName.Substring($root.Length) -notmatch '^[\\/]\.git([\\/]|$)' })
    $given = @($files | Where-Object { @(($_.FullName.Substring($root.Length + 1) -split '[\\/]')[0..50] | Where-Object { $script:GivenFolders -contains $_ }).Count })
    $hidden = @()
    foreach ($file in $files) {
        $relative = $file.FullName.Substring($root.Length + 1)
        $parts = @($relative -split '[\\/]')
        $spoils = if ($given) { $given -notcontains $file } else {
            # A file is only a spoiler by name when it is a document or a script: a program called "challenge" is the challenge.
            $last = $parts[-1]
            $folders = @($parts | Select-Object -SkipLast 1)
            [bool](@($folders | Where-Object { $_ -match $script:SpoilerNames }).Count) -or
                ($last -match $script:SpoilerNames -and $last -match '\.(md|txt|rst|pdf|py|sage|ya?ml|json|sh|js|c|cpp|rs|go|toml)$|^flag')
        }
        if ($spoils) { $hidden += $relative; continue }
        $target = Join-Path $To $relative
        New-Item -ItemType Directory -Force (Split-Path -Parent $target) | Out-Null
        Copy-Item -LiteralPath $file.FullName $target
    }
    if ($hidden) {
        $pile = "$To-spoilers"
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $pile
        foreach ($relative in $hidden) {
            $target = Join-Path $pile $relative
            New-Item -ItemType Directory -Force (Split-Path -Parent $target) | Out-Null
            Copy-Item -LiteralPath (Join-Path $root $relative) $target
        }
        New-ZipFile $pile (Join-Path $To 'spoilers.zip')
        Remove-Item -Recurse -Force $pile
    }
    return $hidden.Count
}

function New-ZipFile([string]$Folder, [string]$Zip) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Remove-Item -Force -ErrorAction SilentlyContinue $Zip
    [IO.Compression.ZipFile]::CreateFromDirectory((Resolve-Path $Folder).ProviderPath, $Zip)
}

function Get-Git {
    $git = Get-Command git -ErrorAction SilentlyContinue
    if (-not $git) { throw 'Git is needed to fetch this one. Install it with: winget install --id Git.Git -e   then open a new PowerShell window.' }
    return $git.Source
}

# Fetches one folder of a repository without downloading the rest.
function Get-GitFolder($Source) {
    $git = Get-Git
    $base = if ($env:SECURITY_LAB_GIT) { $env:SECURITY_LAB_GIT } else { 'https://github.com/' }
    $clone = Join-Path (Get-LabPath 'repositories') ($Source.Repo -replace '/', '--')
    if (-not (Test-Path (Join-Path $clone '.git'))) {
        Write-Step "Fetching $($Source.Repo)"
        $branch = if ($Source.Ref -ne 'HEAD') { @('--branch', $Source.Ref) } else { @() }
        $sparse = if ($Source.Path) { @('--filter=blob:none', '--sparse') } else { @() }
        & $git -c core.longpaths=true clone --quiet --depth 1 @branch @sparse "$base$($Source.Repo).git" $clone
        if ($LASTEXITCODE -ne 0) { Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $clone; throw "Could not fetch $($Source.Repo)." }
        & $git -C $clone config core.longpaths true
    }
    if (-not $Source.Path) { return $clone }
    & $git -C $clone sparse-checkout add $Source.Path
    $folder = Join-Path $clone $Source.Path
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $folder)) { throw "$($Source.Repo) no longer has the folder $($Source.Path). The step's link may have moved." }
    return $folder
}

function Get-ChallengeFolder($Machine, [string]$Id) {
    if ($Machine.os -eq 'linux') { return $(if ($Machine.user -eq 'root') { '/root' } else { "/home/$($Machine.user)" }) + "/challenges/$Id" }
    return "C:\challenges\$Id"
}

function Add-Challenge([string]$Id, [string]$On, [string]$File) {
    $entry = Get-Challenge $Id
    Write-Host "$($entry.title)  ($Id)"
    $source = if ($File) { [pscustomobject]@{ Kind = 'given' } } else { Get-Source $entry }
    if ($source.Kind -eq 'online') {
        Write-Note 'This one is played on its own site, so there is nothing to put on a machine. Opening it.'
        Open-Page $source.Url
        return
    }
    if ($source.Kind -eq 'none') { Write-Note 'This step has no file to fetch. Its page in the guide says what to do.'; return }

    $machine = Select-Machine $entry $On
    $malware = $entry.platform -eq 'mal'
    if ($malware) { Assert-Sealed $machine }
    if ($entry.platform -eq 'macho') { Write-Note "This is a Mac program: it runs on your MacBook. $($machine.name) gets a copy to read." }
    if ($entry.note) { Write-Note $entry.note }

    if ($source.Kind -eq 'page') {
        Write-Note 'This site wants a sign-in, or does not offer a direct download. Opening its page.'
        Open-Page $source.Url
        Write-Note "Download the file there, then run: .\lab add $Id -File <the file>"
        if ($malware) { Write-Note 'Leave the archive closed on this PC. It is opened in the sealed machine only.' }
        return
    }

    $work = Join-Path (Get-LabPath 'work') "challenge-$Id"
    $single = $null
    $spoilers = 0
    switch ($source.Kind) {
        'given' { $single = (Resolve-Path $File).ProviderPath }
        'file' { $single = Get-LabFile $source.Url '' "$Id--$(Split-Path -Leaf ([uri]$source.Url).AbsolutePath)" }
        'own' {
            $own = Join-Path $script:LabRoot "../content/security/files/$Id"
            if (-not (Test-Path $own)) { throw "This is one of our own challenges. Download its file from its page in the guide, then run: .\lab add $Id -File <the file>" }
            $spoilers = Split-Spoilers $own $work
        }
        'git' {
            # Malware is never unpacked on this PC: the whole repository goes over as one closed archive.
            if ($malware) { $single = Get-LabFile "https://github.com/$($source.Repo)/archive/$($source.Ref).zip" '' "$($source.Repo -replace '/', '--').zip" }
            else { $spoilers = Split-Spoilers (Get-GitFolder $source) $work }
        }
    }

    Start-Vm $machine
    Wait-Guest $machine
    Save-Snapshot $machine "before $Id" | Out-Null
    $folder = Get-ChallengeFolder $machine $Id
    $parent = $folder.Substring(0, $folder.Length - $Id.Length - 1)
    if ($single) {
        New-GuestFolder $machine $parent
        New-GuestFolder $machine $folder
        $slash = if ($machine.os -eq 'linux') { '/' } else { '\' }
        Copy-ToGuest $machine $single ($folder + $slash + (Split-Path -Leaf $single))
    } else {
        $zip = Join-Path (Get-LabPath 'work') 'challenge.zip'
        New-ZipFile $work $zip
        New-GuestFolder $machine (Get-GuestFolder $machine)
        if ($machine.os -eq 'linux') {
            Copy-ToGuest $machine $zip '/tmp/lab/challenge.zip'
            Send-Text $machine 'linux-unpack.sh'
            Invoke-Guest $machine '/bin/bash' @('/tmp/lab/linux-unpack.sh', $folder) | Out-Null
        } else {
            Copy-ToGuest $machine $zip 'C:\lab\challenge.zip'
            Copy-ToGuest $machine (Get-SevenZip) 'C:\lab\7za.exe'
            Invoke-Guest $machine 'C:\lab\7za.exe' @('x', '-y', "-o$folder", 'C:\lab\challenge.zip') | Out-Null
        }
    }
    Write-Good "$($entry.title) is in $folder on $($machine.name)."
    if ($spoilers) { Write-Note "spoilers.zip in that folder holds the read-me, source, flag and solution files ($spoilers). Open it when you are done, or if the task text is missing." }
    if ($malware) { Write-Note 'This may be live malware. Keep it in this machine, and go back to the clean snapshot afterwards: .\lab revert ' + $machine.name }
}

function Open-Page([string]$Url) {
    Write-Note $Url
    if (-not $env:SECURITY_LAB_NO_BROWSER) { Start-Process $Url }
}
