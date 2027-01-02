# Writes a small CD image (ISO 9660 with Joliet long names), so that a new machine can read its answer files at first boot
# and an old one can be given its tools as a CD. Plain .NET, nothing to install.

function New-LabIso([string]$Folder, [string]$Path, [string]$Label) {
    $sector = 2048
    $dirs = New-Object Collections.Generic.List[object]
    $files = New-Object Collections.Generic.List[object]

    # Breadth first, parents before children, as the path table needs them.
    $root = @{ Full = (Resolve-Path $Folder).ProviderPath; Name = ''; Parent = 0; Children = @() }
    $dirs.Add($root)
    for ($i = 0; $i -lt $dirs.Count; $i++) {
        $n = 0
        $entries = @()
        foreach ($item in @(Get-ChildItem -LiteralPath $dirs[$i].Full -Force | Sort-Object Name)) {
            $n++
            if ($item.PSIsContainer) {
                $child = @{ Full = $item.FullName; Name = $item.Name; Short = ('D{0:D5}' -f $n); Parent = $i; Dir = $true }
                $dirs.Add($child)
            } else {
                $child = @{ Full = $item.FullName; Name = $item.Name; Short = ('F{0:D5}.BIN;1' -f $n); Size = $item.Length; Dir = $false }
                $files.Add($child)
            }
            $entries += $child
        }
        $dirs[$i].Children = $entries
    }

    $both16 = { param([int]$v) $b = [BitConverter]::GetBytes([uint16]$v); , [byte[]]($b[0], $b[1], $b[1], $b[0]) }
    $both32 = { param([long]$v) $b = [BitConverter]::GetBytes([uint32]$v); , [byte[]]($b[0], $b[1], $b[2], $b[3], $b[3], $b[2], $b[1], $b[0]) }
    $stamp = [byte[]](127, 1, 1, 0, 0, 0, 0)

    $record = {
        param([byte[]]$id, [long]$lba, [long]$size, [bool]$isDir)
        $length = 33 + $id.Length
        if ($length % 2) { $length++ }
        $r = New-Object byte[] $length
        $r[0] = $length
        (& $both32 $lba).CopyTo($r, 2)
        (& $both32 $size).CopyTo($r, 10)
        $stamp.CopyTo($r, 18)
        $r[25] = if ($isDir) { 2 } else { 0 }
        (& $both16 1).CopyTo($r, 28)
        $r[32] = $id.Length
        $id.CopyTo($r, 33)
        , $r
    }
    $name = {
        param($entry, [bool]$joliet)
        if ($joliet) { , [Text.Encoding]::BigEndianUnicode.GetBytes($entry.Name) } else { , [Text.Encoding]::ASCII.GetBytes($entry.Short) }
    }
    # A directory: itself, its parent, then its entries. No record may cross a sector.
    $directory = {
        param([int]$index, [bool]$joliet)
        $out = New-Object IO.MemoryStream
        $key = if ($joliet) { 'J' } else { 'P' }
        $self = $dirs[$index]
        $up = $dirs[$self.Parent]
        $records = @()
        $records += , (& $record ([byte[]](, 0)) $self["${key}Lba"] $self["${key}Size"] $true)
        $records += , (& $record ([byte[]](, 1)) $up["${key}Lba"] $up["${key}Size"] $true)
        foreach ($entry in $self.Children) {
            $lba = if ($entry.Dir) { $entry["${key}Lba"] } else { $entry.Lba }
            $size = if ($entry.Dir) { $entry["${key}Size"] } else { $entry.Size }
            $records += , (& $record (& $name $entry $joliet) $lba $size $entry.Dir)
        }
        foreach ($r in $records) {
            $left = $sector - ($out.Length % $sector)
            if ($left -lt $r.Length) { $out.Write((New-Object byte[] $left), 0, $left) }
            $out.Write($r, 0, $r.Length)
        }
        $pad = ($sector - ($out.Length % $sector)) % $sector
        $out.Write((New-Object byte[] $pad), 0, $pad)
        , $out.ToArray()
    }
    $pathTable = {
        param([bool]$joliet, [bool]$big)
        $out = New-Object IO.MemoryStream
        $key = if ($joliet) { 'J' } else { 'P' }
        for ($i = 0; $i -lt $dirs.Count; $i++) {
            $id = if ($i -eq 0) { [byte[]](, 0) } else { & $name $dirs[$i] $joliet }
            $lba = [BitConverter]::GetBytes([uint32]$dirs[$i]["${key}Lba"])
            $parent = [BitConverter]::GetBytes([uint16]($dirs[$i].Parent + 1))
            if ($big) { [Array]::Reverse($lba); [Array]::Reverse($parent) }
            $out.WriteByte($id.Length); $out.WriteByte(0)
            $out.Write($lba, 0, 4); $out.Write($parent, 0, 2); $out.Write($id, 0, $id.Length)
            if ($id.Length % 2) { $out.WriteByte(0) }
        }
        , $out.ToArray()
    }

    # Sizes first (they do not depend on positions), then positions.
    foreach ($key in 'P', 'J') {
        foreach ($d in $dirs) { $d["${key}Lba"] = 0; $d["${key}Size"] = 0 }
        for ($i = 0; $i -lt $dirs.Count; $i++) { $dirs[$i]["${key}Size"] = (& $directory $i ($key -eq 'J')).Length }
    }
    $tableSize = @{ P = (& $pathTable $false $false).Length; J = (& $pathTable $true $false).Length }
    $next = 19
    $tableLba = @{}
    foreach ($key in 'P', 'J') {
        foreach ($order in 'L', 'M') {
            $tableLba["$key$order"] = $next
            $next += [Math]::Ceiling($tableSize[$key] / $sector)
        }
    }
    foreach ($key in 'P', 'J') { foreach ($d in $dirs) { $d["${key}Lba"] = $next; $next += $d["${key}Size"] / $sector } }
    foreach ($f in $files) { $f.Lba = $next; $next += [Math]::Ceiling($f.Size / $sector) }
    $total = $next

    $descriptor = {
        param([bool]$joliet)
        $key = if ($joliet) { 'J' } else { 'P' }
        $d = New-Object byte[] $sector
        $text = {
            param([int]$at, [int]$length, [string]$value)
            $bytes = if ($joliet) { [Text.Encoding]::BigEndianUnicode.GetBytes($value.PadRight([Math]::Floor($length / 2))) } else { [Text.Encoding]::ASCII.GetBytes($value.PadRight($length)) }
            [Array]::Copy($bytes, 0, $d, $at, [Math]::Min($length, $bytes.Length))
        }
        $d[0] = if ($joliet) { 2 } else { 1 }
        [Text.Encoding]::ASCII.GetBytes('CD001').CopyTo($d, 1)
        $d[6] = 1
        & $text 8 32 ''
        & $text 40 32 $(if ($joliet) { $Label } else { $Label.ToUpperInvariant() })
        (& $both32 $total).CopyTo($d, 80)
        if ($joliet) { ([byte[]](0x25, 0x2F, 0x45)).CopyTo($d, 88) }
        (& $both16 1).CopyTo($d, 120)
        (& $both16 1).CopyTo($d, 124)
        (& $both16 $sector).CopyTo($d, 128)
        (& $both32 $tableSize[$key]).CopyTo($d, 132)
        [BitConverter]::GetBytes([uint32]$tableLba["${key}L"]).CopyTo($d, 140)
        $m = [BitConverter]::GetBytes([uint32]$tableLba["${key}M"]); [Array]::Reverse($m); $m.CopyTo($d, 148)
        (& $record ([byte[]](, 0)) $dirs[0]["${key}Lba"] $dirs[0]["${key}Size"] $true).CopyTo($d, 156)
        & $text 190 623 ''
        foreach ($at in 813, 830, 847, 864) { [Text.Encoding]::ASCII.GetBytes('0' * 16).CopyTo($d, $at) }
        $d[881] = 1
        , $d
    }

    $stream = [IO.File]::Create($Path)
    try {
        $put = {
            param([byte[]]$bytes)
            $stream.Write($bytes, 0, $bytes.Length)
            $pad = ($sector - ($bytes.Length % $sector)) % $sector
            $stream.Write((New-Object byte[] $pad), 0, $pad)
        }
        & $put (New-Object byte[] ($sector * 16))
        & $put (& $descriptor $false)
        & $put (& $descriptor $true)
        $end = New-Object byte[] $sector
        $end[0] = 255; [Text.Encoding]::ASCII.GetBytes('CD001').CopyTo($end, 1); $end[6] = 1
        & $put $end
        foreach ($joliet in $false, $true) { foreach ($big in $false, $true) { & $put (& $pathTable $joliet $big) } }
        foreach ($joliet in $false, $true) { for ($i = 0; $i -lt $dirs.Count; $i++) { & $put (& $directory $i $joliet) } }
        foreach ($f in $files) {
            $in = [IO.File]::OpenRead($f.Full)
            try { $in.CopyTo($stream) } finally { $in.Dispose() }
            $pad = ($sector - ($f.Size % $sector)) % $sector
            $stream.Write((New-Object byte[] $pad), 0, $pad)
        }
    } finally { $stream.Dispose() }
    return $Path
}
