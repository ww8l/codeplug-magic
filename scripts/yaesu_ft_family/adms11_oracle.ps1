# Load our FT3D card files through Yaesu's own ADMS-11, headless, by reflection:
# its own model-header check (Database.IsChk10ByteHeader), its own checksum, its
# own ReadSdData layout (+256 above 65216), Database.Decode(), a dump of what it
# decoded, then Encode() and a diff against the bytes it was given.
# Usage (in the VM worker): set $exe, $ns, $files before dot-sourcing.
$ErrorActionPreference = 'Stop'
[Environment]::CurrentDirectory = [IO.Path]::GetDirectoryName($exe)
$asm = [Reflection.Assembly]::LoadFrom($exe)
$T = { param($n) $asm.GetType("$ns.$n", $true) }
$dbT = & $T 'Database'
$setT = & $T 'Settings'
$bf = [Reflection.BindingFlags]'Static,NonPublic,Public,Instance'
$out = New-Object System.Text.StringBuilder

foreach ($f in $files) {
    $file = [IO.File]::ReadAllBytes($f)
    [void]$out.AppendLine("FILE $f $($file.Length)")
    $hdr = New-Object byte[] 10; [Array]::Copy($file, 544, $hdr, 0, 10)
    $args1 = New-Object 'object[]' 1; $args1[0] = [byte[]]$hdr
    try { $ok = $dbT.GetMethod('IsChk10ByteHeader', $bf).Invoke($null, $args1) } catch { $ok = "REFUSED " + $_.Exception.InnerException.GetType().Name }
    [void]$out.AppendLine("HEADER $ok $(($hdr | % { $_.ToString('X2') }) -join '')")
    # AdmsForm.calc_chkSum / getChkSum, transcribed (private to a Form).
    $sum = [uint32]0; for ($i = 0; $i -lt 130492; $i++) { $sum = [uint32](($sum + $file[$i]) -band 0xFFFFFFFF) }
    $stored = ([uint32]$file[130492] -shl 24) + ([uint32]$file[130493] -shl 16) + ([uint32]$file[130494] -shl 8) + $file[130495]
    [void]$out.AppendLine("CHKSUM calc=$sum stored=$stored ok=$($sum -eq $stored)")

    # AdmsForm's load: Settings from the header, then ReadSdData, then Decode.
    $s = $setT.GetProperty('Instance', $bf).GetValue($null)
    $s.CpuType = [int]$hdr[5]; $s.CountryType = [int]$hdr[7]
    if ($hdr[8] -eq 0) { $s.ExpType = 0; $s.ExpSW = [int]$hdr[9] } elseif ($hdr[9] -eq 0) { $s.ExpType = 1 } else { $s.ExpType = 2 }
    [void]$out.AppendLine("SETTINGS cpu=$($s.CpuType) country=$($s.CountryType) dest=$($s.Destination)")
    $db = [Activator]::CreateInstance($dbT)
    $buf = $db.Buffer
    for ($i = 0; $i -lt 65216; $i++) { $buf[$i] = $file[$i] }
    for ($j = 65216; $j -lt 130496; $j++) { $buf[$j + 256] = $file[$j] }
    $orig = [byte[]]$buf.Clone()
    try { $db.Decode(); [void]$out.AppendLine("DECODE True") }
    catch { [void]$out.AppendLine("DECODE False " + $_.Exception.InnerException) }

    for ($i = 0; $i -lt 16; $i++) {
        $m = $db.NormalMemory[$i]
        $banks = @(); for ($b = 0; $b -lt 24; $b++) { if ($m.Bank[$b]) { $banks += ($b + 1) } }
        [void]$out.AppendLine(("MEM {0} use={1} rx={2} tx={3} shiftdir={4} shift={5} mode={6} dig={7} sql={8} tone={9} dcs={10} pwr={11} step={12} autostep={13} name=[{14}] banks={15}" -f
            ($i + 1), $m.MemUse, $m.RxFrq, $m.TxFrq, $m.ShiftDir, $m.ShiftFrq, $m.Mode, $m.DigAnalog, $m.SqlType,
            $m.ToneFrq, $m.DcsCode, $m.TxOut, $m.Step, $m.AutoStep, $m.MemName, ($banks -join ',')))
    }
    $live = 0; foreach ($m in $db.NormalMemory) { if ($m.MemUse) { $live++ } }
    [void]$out.AppendLine("LIVE $live")
    for ($b = 0; $b -lt 3; $b++) { $k = $db.MemoryBank[$b]; [void]$out.AppendLine("BANK $($b + 1) name=[$($k.BankName)] width=$($k.BankWidth)") }
    foreach ($p in $dbT.GetProperties()) {
        if ($p.GetIndexParameters().Length) { continue }
        $v = $p.GetValue($db, $null)
        if ($v -is [string] -or $v -is [int] -or $v -is [bool] -or $v -is [decimal]) { [void]$out.AppendLine("SET $($p.Name)=$v") }
    }

    try { $db.Encode(); [void]$out.AppendLine("REENCODE True") }
    catch { [void]$out.AppendLine("REENCODE False " + $_.Exception.InnerException) }
    $diff = @(); for ($i = 0; $i -lt $orig.Length; $i++) { if ($orig[$i] -ne $buf[$i]) { $diff += $i } }
    [void]$out.AppendLine("DIFF differing=$($diff.Count)")
    foreach ($i in ($diff | Select-Object -First 400)) {
        $at = if ($i -ge 65472) { $i - 256 } else { $i }
        [void]$out.AppendLine(("  body 0x{0:X5} ours {1:X2} adms {2:X2}" -f $at, $orig[$i], $buf[$i]))
    }
}
$out.ToString()
